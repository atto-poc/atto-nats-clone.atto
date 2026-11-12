package dev.oreslang;

import dev.oreslang.compiler.OresCompiler;
import java.io.InputStream;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.net.SocketException;
import java.net.SocketTimeoutException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.util.HexFormat;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;
import org.graalvm.polyglot.Context;
import org.graalvm.polyglot.Source;
import org.junit.jupiter.api.Test;
import static org.junit.jupiter.api.Assertions.*;

/** Real single-client Atto NIO2 binary PUB framing, NOT NATS routing. */
final class AttoNatsNativeNioPubFramingGuestTest {
    private static final String EXPECTED_GUEST_BLOB =
            "92df44bfa3524997f3aface0c982b73bb3b83a6d";
    private static final String GUEST_PATH =
            "guest/atto-nats/native_nio_nats_pub_framing.atto";

    @FunctionalInterface
    interface Scenario {
        void run(Socket socket) throws Exception;
    }

    static String line(InputStream stream) throws Exception {
        byte[] output = new byte[4096];
        int length = 0;
        while (length < output.length) {
            int b = stream.read();
            if (b < 0) throw new java.io.EOFException("truncated NATS line");
            output[length++] = (byte) b;
            if (length >= 2 && output[length - 2] == 13 &&
                    output[length - 1] == 10) {
                return new String(output, 0, length - 2, StandardCharsets.US_ASCII);
            }
            if (b == 10) throw new IllegalArgumentException("bare LF");
        }
        throw new IllegalArgumentException("oversize line");
    }

    static void expectClosed(Socket socket) throws Exception {
        try {
            assertEquals(-1, socket.getInputStream().read(),
                    "invalid/partial PUB must close without output");
        } catch (SocketException reset) {
            assertTrue(reset.getMessage() != null &&
                    reset.getMessage().toLowerCase(Locale.ROOT).contains("reset"),
                    "unexpected socket error: " + reset);
        }
    }

    static void write(Socket socket, byte[] bytes) throws Exception {
        socket.getOutputStream().write(bytes);
        socket.getOutputStream().flush();
    }

    static byte[] ascii(String value) {
        return value.getBytes(StandardCharsets.US_ASCII);
    }

    static void runGuest(Scenario scenario) throws Exception {
        int port;
        try (ServerSocket portProbe = new ServerSocket(0, 1,
                InetAddress.getByAddress(new byte[] {127, 0, 0, 1}))) {
            port = portProbe.getLocalPort();
        }
        byte[] original = Files.readAllBytes(Path.of(GUEST_PATH));
        MessageDigest sha = MessageDigest.getInstance("SHA-1");
        sha.update(("blob " + original.length + "\0").getBytes(StandardCharsets.US_ASCII));
        sha.update(original);
        assertEquals(EXPECTED_GUEST_BLOB, HexFormat.of().formatHex(sha.digest()),
                "carrier must run the exact canonical Atto PUB guest");
        String source = new String(original, StandardCharsets.UTF_8)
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
                            "atto-nats-native-binary-pub.atto")
                            .mimeType(OresLanguage.MIME_TYPE).build());
                } catch (Exception failure) {
                    throw new RuntimeException("real Atto PUB guest failed", failure);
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
                } catch (java.net.ConnectException startup) {
                    Thread.sleep(50); // external JUnit client only
                }
            }
            assertNotNull(connected, "Atto native NIO2 listener did not start");
            try (Socket client = connected) {
                client.setSoTimeout(5000);
                assertEquals("INFO {\"server_id\":\"atto-nats-native-nio-probe\","
                        + "\"version\":\"0.0.0\",\"max_payload\":1048576}",
                        line(client.getInputStream()));
                scenario.run(client);
            }
            running.get(10, TimeUnit.SECONDS);
        }
    }

    @Test
    void binaryBodyCannotInjectPingAndFragmentedPublishCompletes() throws Exception {
        runGuest(socket -> {
            write(socket, ascii("PUB events.created 8\r\nPING"));
            // Body contains a partial PING; no response may be emitted yet.
            socket.setSoTimeout(200);
            assertThrows(SocketTimeoutException.class,
                    () -> socket.getInputStream().read());
            socket.setSoTimeout(5000);
            write(socket, new byte[] {13, 10, 0, (byte) 255, 13, 10});
            write(socket, ascii("PING\r\n"));
            assertEquals("PONG", line(socket.getInputStream()));
            socket.setSoTimeout(250);
            assertThrows(SocketTimeoutException.class,
                    () -> socket.getInputStream().read(),
                    "a payload-embedded PING must not dispatch");
            socket.setSoTimeout(5000);
        });
    }

    @Test
    void zeroAndBinaryPayloadsCanBePipelined() throws Exception {
        runGuest(socket -> {
            write(socket, ascii("PUB x 0\r\n\r\nPUB x 3\r\n"));
            write(socket, new byte[] {0, 13, 10, 13, 10});
            write(socket, ascii("PING\r\nPING\r\n"));
            assertEquals("PONG", line(socket.getInputStream()));
            assertEquals("PONG", line(socket.getInputStream()));
        });
    }

    @Test
    void rejectsIncorrectPayloadTerminator() throws Exception {
        runGuest(socket -> {
            write(socket, ascii("PUB foo 2\r\nabZZ"));
            expectClosed(socket);
        });
    }

    @Test
    void rejectsOverlimitLengthsInvalidSubjectsAndUnsupportedControl()
            throws Exception {
        for (String invalid : new String[] {
                "PUB foo 1048577\r\n",
                "PUB foo.* 1\r\nx\r\n",
                "PUB foo..bar 1\r\nx\r\n",
                "PUB foo 00\r\n\r\n",
                "PUB foo -1\r\n",
                "CONNECT {\"verbose\":true}\r\n"
        }) {
            runGuest(socket -> {
                write(socket, ascii(invalid));
                expectClosed(socket);
            });
        }
    }

    @Test
    void truncatedBinaryBodyIsDiscardedOnInputEof() throws Exception {
        runGuest(socket -> {
            write(socket, ascii("PUB foo 5\r\nx"));
            socket.shutdownOutput();
            expectClosed(socket);
        });
    }
}
