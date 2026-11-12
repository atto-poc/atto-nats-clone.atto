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

/** Real single-client Atto NIO2 control syntax, NOT auth/routing. */
final class AttoNatsNativeNioControlAdmissionGuestTest {
    private static final String EXPECTED_GUEST_BLOB =
            "3b724ed21f232c0422bdaa324c9ef8bf0f919666";
    private static final String GUEST_PATH =
            "guest/atto-nats/native_nio_nats_control_admission.atto";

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
                "carrier must run the exact canonical Atto control guest");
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
                            "atto-nats-native-control-admission.atto")
                            .mimeType(OresLanguage.MIME_TYPE).build());
                } catch (Exception failure) {
                    throw new RuntimeException("real Atto control guest failed", failure);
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
    void fragmentedConnectAndPipelinedSubUnsubPing() throws Exception {
        runGuest(socket -> {
            write(socket, ascii("CON"));
            socket.setSoTimeout(150);
            assertThrows(SocketTimeoutException.class, () -> socket.getInputStream().read());
            socket.setSoTimeout(5000);
            write(socket, ascii("NECT {\"verbose\":false,\"pedantic\":false}\r\n"));
            write(socket, ascii("SUB orders.* A7\r\nUNSUB A7 2\r\nPING\r\n"));
            assertEquals("PONG", line(socket.getInputStream()));
            socket.setSoTimeout(200);
            assertThrows(SocketTimeoutException.class, () -> socket.getInputStream().read(),
                    "syntax-only controls MUST NOT emit unsolicited MSG or +OK");
        });
    }

    @Test
    void queueNameAlphanumericSidAndAutoUnsubAreSyntacticallyAccepted()
            throws Exception {
        runGuest(socket -> {
            write(socket, ascii("CONNECT {}\r\nSUB orders.> q-worker Z9\r\n"
                    + "UNSUB Z9 0\r\nPING\r\n"));
            assertEquals("PONG", line(socket.getInputStream()));
        });
    }

    @Test
    void repeatedSubAndUnsubResetByteStateBetweenCommands() throws Exception {
        runGuest(socket -> {
            write(socket, ascii("CONNECT {}\r\nSUB a.* 1\r\nSUB b.> q_team 2\r\n"
                    + "UNSUB 1\r\nUNSUB 2 8\r\nSUB c 3\r\nPING\r\n"));
            assertEquals("PONG", line(socket.getInputStream()));
        });
    }

    @Test
    void rejectsCommandsBeforeConnectDuplicateConnectAndServerOnlyPong()
            throws Exception {
        for (String invalid : new String[] {
                "SUB orders.* 1\r\n",
                "UNSUB 1\r\n",
                "PUB orders.new 0\r\n\r\n",
                "PONG\r\n",
                "CONNECT {}\r\nCONNECT {}\r\n",
                "CONNECT {}\r\nCONNECT {\"verbose\":false,\"pedantic\":false}\r\n"
        }) {
            runGuest(socket -> {
                write(socket, ascii(invalid));
                expectClosed(socket);
            });
        }
    }

    @Test
    void rejectsUnsupportedConnectJsonAndIncompleteHeaders()
            throws Exception {
        for (String invalid : new String[] {
                "CONNECT {\"auth_token\":\"not-validated\"}\r\n",
                "CONNECT {\"verbose\":true}\r\n",
                "CONNECT {\"verbose\":false,\"pedantic\":false}\n",
                "CONNECT {\r\n",
                "CONNECT []\r\n"
        }) {
            runGuest(socket -> {
                write(socket, ascii(invalid));
                if (invalid.equals("CONNECT {\r\n")) {
                    socket.shutdownOutput();
                }
                expectClosed(socket);
            });
        }
        runGuest(socket -> {
            write(socket, ascii("CONNECT {\"verbose\":false"));
            socket.shutdownOutput();
            expectClosed(socket);
        });
    }

    @Test
    void rejectsWildcardMisplacementBadSidsAndUnsubLimits()
            throws Exception {
        for (String invalid : new String[] {
                "SUB orders.>.x Z9\r\n",
                "SUB orders..x Z9\r\n",
                "SUB orders.x* Z9\r\n",
                "SUB orders.* bad_sid\r\n",
                "SUB orders.* q-worker bad_sid\r\n",
                "SUB orders.*\r\n",
                "UNSUB Z9 -1\r\n",
                "UNSUB Z9 1000001\r\n",
                "UNSUB Z9 00\r\n",
                "UNSUB Z9 \r\n"
        }) {
            runGuest(socket -> {
                write(socket, ascii("CONNECT {}\r\n" + invalid));
                expectClosed(socket);
            });
        }
    }

    @Test
    void rejectsOverBudgetControlLines() throws Exception {
        runGuest(socket -> {
            String huge = "CONNECT " + "a".repeat(4200);
            write(socket, ascii(huge));
            expectClosed(socket);
        });
        runGuest(socket -> {
            write(socket, ascii("CONNECT {}\r\nSUB " + "a".repeat(1030) + " 1\r\n"));
            expectClosed(socket);
        });
    }
}
