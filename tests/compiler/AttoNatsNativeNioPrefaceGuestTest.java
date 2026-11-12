package dev.oreslang;

import dev.oreslang.compiler.OresCompiler;
import java.io.InputStream;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.security.MessageDigest;
import java.util.HexFormat;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;
import org.graalvm.polyglot.Context;
import org.graalvm.polyglot.Source;
import org.junit.jupiter.api.Test;
import static org.junit.jupiter.api.Assertions.*;

/** Real Atto NIO2 INFO/PING/PONG fragmented/pipelined guest; not a broker. */
final class AttoNatsNativeNioPrefaceGuestTest {
    private static final String EXPECTED_GUEST_BLOB = "25249bf44d0026da71c0b58263314d61ac8c7535";

    // A peer may observe EOF or TCP RST when the async channel closes with
    // unread invalid bytes. Both are terminal; neither may deliver a PONG.
    static void expectPeerClosed(InputStream stream) throws Exception {
        try {
            assertEquals(-1, stream.read(), "unexpected server output before close");
        } catch (java.net.SocketException reset) {
            assertTrue(reset.getMessage() != null &&
                    reset.getMessage().toLowerCase(java.util.Locale.ROOT)
                            .contains("reset"),
                    "unexpected socket failure: " + reset);
        }
    }

    static String line(InputStream stream) throws Exception {
        byte[] data = new byte[4096];
        int len = 0;
        while (len < data.length) {
            int b = stream.read();
            if (b < 0) throw new java.io.EOFException("truncated control line");
            data[len++] = (byte) b;
            if (len >= 2 && data[len - 2] == 13 && data[len - 1] == 10) {
                return new String(data, 0, len - 2,
                        java.nio.charset.StandardCharsets.US_ASCII);
            }
            if (b == 10) throw new IllegalArgumentException("bare LF");
        }
        throw new IllegalArgumentException("oversize line");
    }

    @Test void realAttoNioGuestSendsInfoAndPongAfterFragmentedPing() throws Exception {
        int port;
        try (ServerSocket portProbe = new ServerSocket(0, 1,
                InetAddress.getByAddress(new byte[] {127, 0, 0, 1}))) {
            port = portProbe.getLocalPort();
        }
        byte[] originalGuest = Files.readAllBytes(Path.of(
                "guest/atto-nats/native_nio_nats_preface.atto"));
        MessageDigest sha = MessageDigest.getInstance("SHA-1");
        sha.update(("blob " + originalGuest.length + "\0").getBytes(
                StandardCharsets.US_ASCII));
        sha.update(originalGuest);
        assertEquals(EXPECTED_GUEST_BLOB, HexFormat.of().formatHex(sha.digest()),
                "carrier must execute the exact canonical AttoNATS guest blob");
        String source = new String(originalGuest, StandardCharsets.UTF_8)
                .replace("__PORT__", Integer.toString(port));
        assertDoesNotThrow(() -> OresCompiler.parseAndTypeCheck(source));
        try (ExecutorService executor = Executors.newSingleThreadExecutor()) {
            Future<?> running = executor.submit(() -> {
                try (Context ctx = Context.newBuilder(OresLanguage.ID)
                        .allowAllAccess(false)
                        .arguments(OresLanguage.ID,
                                new String[] {"--ores-capabilities=NETWORK"})
                        .build()) {
                    ctx.eval(Source.newBuilder(OresLanguage.ID, source,
                            "atto-nats-native-nio-preface.atto")
                            .mimeType(OresLanguage.MIME_TYPE).build());
                } catch (Exception e) {
                    throw new RuntimeException("Atto-native TCP guest failed", e);
                }
            });
            Socket connected = null;
            for (int i = 0; i < 120; i++) {
                if (running.isDone()) {
                    running.get(1, TimeUnit.SECONDS);
                    break;
                }
                try {
                    connected = new Socket("127.0.0.1", port);
                    break;
                } catch (java.net.ConnectException starting) {
                    Thread.sleep(50);
                }
            }
            assertNotNull(connected, "real Atto listener failed to start");
            try (Socket client = connected) {
                client.setSoTimeout(5000);
                String info = line(client.getInputStream());
                assertEquals("INFO {\"server_id\":\"atto-nats-native-nio-probe\","
                        + "\"version\":\"0.0.0\",\"max_payload\":1048576}", info);
                client.getOutputStream().write(new byte[] {'P', 'I'});
                client.getOutputStream().flush();
                Thread.sleep(40); // Explicit network fragmentation, test-only.
                client.getOutputStream().write(new byte[] {'N', 'G', 13, 10});
                client.getOutputStream().flush();
                assertEquals("PONG", line(client.getInputStream()));
                // Two pipelined frames in a single client write must produce
                // two separate responses; neither may be swallowed.
                client.getOutputStream().write(
                        "PING\r\nPING\r\n".getBytes(
                                java.nio.charset.StandardCharsets.US_ASCII));
                client.getOutputStream().flush();
                assertEquals("PONG", line(client.getInputStream()));
                assertEquals("PONG", line(client.getInputStream()));

                // A malformed command must fail closed, not receive a PONG.
                client.getOutputStream().write(
                        new byte[] {'P', 'I', 'N', 'X', 13, 10});
                client.getOutputStream().flush();
                expectPeerClosed(client.getInputStream());
            }
            running.get(10, TimeUnit.SECONDS);
        }
    }
    @Test void partialPingOnClientEofClosesWithoutPong() throws Exception {
        int port;
        try (ServerSocket portProbe = new ServerSocket(0, 1,
                InetAddress.getByAddress(new byte[] {127, 0, 0, 1}))) {
            port = portProbe.getLocalPort();
        }
        byte[] originalGuest = Files.readAllBytes(Path.of(
                "guest/atto-nats/native_nio_nats_preface.atto"));
        MessageDigest sha = MessageDigest.getInstance("SHA-1");
        sha.update(("blob " + originalGuest.length + "\0").getBytes(
                StandardCharsets.US_ASCII));
        sha.update(originalGuest);
        assertEquals(EXPECTED_GUEST_BLOB, HexFormat.of().formatHex(sha.digest()));
        String source = new String(originalGuest, StandardCharsets.UTF_8)
                .replace("__PORT__", Integer.toString(port));
        assertDoesNotThrow(() -> OresCompiler.parseAndTypeCheck(source));
        try (ExecutorService executor = Executors.newSingleThreadExecutor()) {
            Future<?> running = executor.submit(() -> {
                try (Context ctx = Context.newBuilder(OresLanguage.ID)
                        .allowAllAccess(false)
                        .arguments(OresLanguage.ID,
                                new String[] {"--ores-capabilities=NETWORK"})
                        .build()) {
                    ctx.eval(Source.newBuilder(OresLanguage.ID, source,
                            "atto-nats-native-nio-partial-eof.atto")
                            .mimeType(OresLanguage.MIME_TYPE).build());
                } catch (Exception e) {
                    throw new RuntimeException("Atto-native EOF guest failed", e);
                }
            });
            Socket connected = null;
            for (int i = 0; i < 120; i++) {
                if (running.isDone()) {
                    running.get(1, TimeUnit.SECONDS);
                    break;
                }
                try {
                    connected = new Socket("127.0.0.1", port);
                    break;
                } catch (java.net.ConnectException starting) {
                    Thread.sleep(50); // External test-client wait only.
                }
            }
            assertNotNull(connected, "real Atto listener failed to start");
            try (Socket client = connected) {
                client.setSoTimeout(5000);
                assertTrue(line(client.getInputStream()).startsWith("INFO {"));
                client.getOutputStream().write(new byte[] {'P', 'I'});
                client.getOutputStream().flush();
                client.shutdownOutput();
                expectPeerClosed(client.getInputStream());
            }
            running.get(10, TimeUnit.SECONDS);
        }
    }

}
