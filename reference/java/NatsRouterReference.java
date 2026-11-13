import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;

/**
 * Independent Java counterpart to the Rust Core NATS deterministic routing
 * oracle. This is NOT a TCP broker, Atto host adapter, or JetStream service.
 */
public final class NatsRouterReference {
    private record Sub(long id, String pattern, String queue) { }
    private final TreeMap<Long, Sub> subs = new TreeMap<>();
    private final TreeMap<String, Long> cursors = new TreeMap<>();
    private final int maximum;

    public NatsRouterReference(int maximum) {
        if (maximum < 1 || maximum > 10_000) throw new IllegalArgumentException("maximum");
        this.maximum = maximum;
    }
    private static boolean valid(String value, boolean wildcard) {
        if (value == null || value.isEmpty()) return false;
        String[] parts = value.split("\\.", -1);
        for (int i = 0; i < parts.length; i++) {
            String p = parts[i];
            if (p.isEmpty()) return false;
            if (wildcard && (p.equals("*") || (p.equals(">") && i == parts.length - 1))) continue;
            for (int j = 0; j < p.length(); j++) {
                char ch = p.charAt(j);
                if (Character.isWhitespace(ch) || Character.isISOControl(ch) || ch == '*' || ch == '>') return false;
            }
        }
        return true;
    }
    private static boolean matches(String pattern, String subject) {
        if (!valid(subject, false) || !valid(pattern, true)) return false;
        String[] p = pattern.split("\\.");
        String[] s = subject.split("\\.");
        for (int i = 0; i < p.length; i++) {
            if (p[i].equals(">")) return s.length > i;
            if (i >= s.length || (!p[i].equals("*") && !p[i].equals(s[i]))) return false;
        }
        return p.length == s.length;
    }
    public void subscribe(long id, String pattern, String queue) {
        if (id <= 0 || !valid(pattern, true) || queue != null
                && (queue.isEmpty() || queue.chars().anyMatch(Character::isWhitespace))
                || subs.containsKey(id) || subs.size() >= maximum) {
            throw new IllegalArgumentException("invalid or duplicate subscription");
        }
        subs.put(id, new Sub(id, pattern, queue));
    }
    public boolean unsubscribe(long id) { return subs.remove(id) != null; }
    public List<Long> recipients(String subject) {
        if (!valid(subject, false)) return List.of();
        ArrayList<Long> direct = new ArrayList<>();
        TreeMap<String, List<Long>> grouped = new TreeMap<>();
        for (Sub sub : subs.values()) {
            if (!matches(sub.pattern(), subject)) continue;
            if (sub.queue() == null) direct.add(sub.id());
            else grouped.computeIfAbsent(sub.queue(), ignored -> new ArrayList<>()).add(sub.id());
        }
        for (Map.Entry<String, List<Long>> group : grouped.entrySet()) {
            long current = cursors.getOrDefault(group.getKey(), 0L);
            List<Long> eligible = group.getValue();
            direct.add(eligible.get((int) Long.remainderUnsigned(current, eligible.size())));
            cursors.put(group.getKey(), current + 1);
        }
        direct.sort(Long::compare);
        return List.copyOf(direct);
    }
    private static NatsRouterReference makeRouter() {
        NatsRouterReference router = new NatsRouterReference(512);
        for (long id = 1; id <= 512; id++) {
            router.subscribe(id, "events.orders.created", id > 256 ? "workers" : null);
        }
        return router;
    }
    private static long[] execute(NatsRouterReference router, int iterations) {
        long checksum = 0xcbf29ce484222325L;
        long deliveries = 0;
        for (int n = 0; n < iterations; n++) {
            List<Long> recipients = router.recipients("events.orders.created");
            if (recipients.size() != 257) throw new AssertionError("routing cardinality");
            deliveries += recipients.size();
            for (long id : recipients) {
                checksum ^= id;
                checksum *= 0x100000001b3L;
            }
        }
        return new long[] { deliveries, checksum };
    }
    public static void main(String[] args) {
        NatsRouterReference fixture = new NatsRouterReference(10);
        fixture.subscribe(1, "orders.*", null);
        fixture.subscribe(2, "orders.created", "workers");
        fixture.subscribe(3, "orders.shipped", "workers");
        fixture.subscribe(4, "orders.>", "workers");
        if (!fixture.recipients("orders.created").equals(List.of(1L, 2L))
                || !fixture.recipients("orders.created").equals(List.of(1L, 4L))
                || !fixture.recipients("orders.shipped").equals(List.of(1L, 3L))) {
            throw new AssertionError("Rust oracle fixture mismatch");
        }
        fixture.unsubscribe(3);
        if (!fixture.recipients("orders.shipped").equals(List.of(1L, 4L))) {
            throw new AssertionError("unsubscribed routing mismatch");
        }
        int count = args.length == 0 ? 5000 : Integer.parseInt(args[0]);
        if (count < 1 || count > 100_000) throw new IllegalArgumentException("iterations");
        execute(makeRouter(), 2000);
        long start = System.nanoTime();
        long[] result = execute(makeRouter(), count);
        long nanos = System.nanoTime() - start;
        System.out.println("LANG=java SCOPE=ROUTER_MODEL_ONLY MESSAGES=" + count
                + " DELIVERIES=" + result[0] + " CHECKSUM=" + Long.toUnsignedString(result[1])
                + " ELAPSED_NS=" + nanos + " ATTO_GUEST=NOT_EXECUTED");
    }
}
