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

/** Native Atto NIO2 ephemeral credential check, NOT production auth. */
final class AttoNatsNativeNioEphemeralAuthGuestTest {
    private static final String EXPECTED_GUEST_BLOB =
            "5c9b57cb696a3175bb34f9c90d4d753c5638724b";
    private static final String GUEST_PATH =
            "guest/atto-nats/native_nio_nats_ephemeral_auth.atto";

    @FunctionalInterface
    interface Scenario {
        void run(Socket socket, String token) throws Exception;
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
                "carrier must run the exact canonical Atto ephemeral auth guest");
        byte[] secret = new byte[32];
        new java.security.SecureRandom().nextBytes(secret);
        final String token = HexFormat.of().formatHex(secret);
        // The Git source contains only a placeholder; secret exists for this
        // isolated JUnit invocation and is never committed or logged.
        java.util.StringJoiner numbers = new java.util.StringJoiner(", ");
        for (byte value : token.getBytes(StandardCharsets.US_ASCII)) {
            numbers.add(Integer.toString(Byte.toUnsignedInt(value)));
        }
        final String tokenValues = numbers.toString();
        String source = new String(original, StandardCharsets.UTF_8)
                .replace("__PORT__", Integer.toString(port))
                .replace("__EXPECTED_AUTH_TOKEN_BYTES__", tokenValues);
        assertDoesNotThrow(() -> OresCompiler.parseAndTypeCheck(source));
        try (ExecutorService executor = Executors.newSingleThreadExecutor()) {
            Future<?> running = executor.submit(() -> {
                try (Context ctx = Context.newBuilder(OresLanguage.ID)
                        .allowAllAccess(false)
                        .arguments(OresLanguage.ID,
                                new String[] {"--ores-capabilities=NETWORK"})
                        .build()) {
                    ctx.eval(Source.newBuilder(OresLanguage.ID, source,
                            "atto-nats-native-ephemeral-auth.atto")
                            .mimeType(OresLanguage.MIME_TYPE).build());
                } catch (Exception failure) {
                    throw new RuntimeException("real Atto ephemeral auth guest failed", failure);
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
                scenario.run(client, token);
            }
            running.get(10, TimeUnit.SECONDS);
        }
    }

    private static String auth(String token) {
        return "CONNECT {\"auth_token\":\"" + token + "\"}\r\n";
    }

    @Test
    void validEphemeralTokenAllowsSyntaxAfterFragmentedConnect() throws Exception {
        runGuest((socket, token) -> {
            String wire = auth(token);
            write(socket, ascii(wire.substring(0, 18)));
            socket.setSoTimeout(120);
            assertThrows(SocketTimeoutException.class, () -> socket.getInputStream().read());
            socket.setSoTimeout(5000);
            write(socket, ascii(wire.substring(18) +
                    "SUB orders.* a9\r\nUNSUB a9 2\r\nPING\r\n"));
            assertEquals("PONG", line(socket.getInputStream()));
            socket.setSoTimeout(200);
            assertThrows(SocketTimeoutException.class, () -> socket.getInputStream().read(),
                    "SUB does not register or deliver messages in this fixture");
        });
    }

    @Test
    void reorderedJsonKeysAndSpacesAreParsedWithoutCredentialBypass()
            throws Exception {
        runGuest((socket, token) -> {
            String wire = "CONNECT { \"pedantic\" : true , \"auth_token\" : \"" +
                    token + "\" , \"verbose\" : false }\r\n";
            write(socket, ascii(wire + "PING\r\n"));
            assertEquals("PONG", line(socket.getInputStream()));
        });
    }

    @Test
    void wrongTokenIsRejectedBeforeSubAdmission() throws Exception {
        runGuest((socket, token) -> {
            char replacement = token.charAt(0) == 'a' ? 'b' : 'a';
            String wrong = replacement + token.substring(1);
            write(socket, ascii(auth(wrong) + "SUB orders.* a9\r\nPING\r\n"));
            expectClosed(socket);
        });
    }

    @Test
    void missingTokenAndUnsupportedKeysFailClosed() throws Exception {
        runGuest((socket, token) -> {
            write(socket, ascii("CONNECT {\"verbose\":false}\r\n"));
            expectClosed(socket);
        });
        runGuest((socket, token) -> {
            write(socket, ascii("CONNECT {\"auth_token\":\"" + token +
                    "\",\"extra\":\"unchecked\"}\r\n"));
            expectClosed(socket);
        });
    }

    @Test
    void duplicateKeysAndTrailingCommasFailClosed() throws Exception {
        runGuest((socket, token) -> {
            write(socket, ascii("CONNECT {\"auth_token\":\"" + token +
                    "\",\"auth_token\":\"" + token + "\"}\r\n"));
            expectClosed(socket);
        });
        runGuest((socket, token) -> {
            write(socket, ascii("CONNECT {\"auth_token\":\"" + token +
                    "\",\"verbose\":true,\"verbose\":false}\r\n"));
            expectClosed(socket);
        });
        runGuest((socket, token) -> {
            write(socket, ascii("CONNECT {\"auth_token\":\"" + token + "\",}\r\n"));
            expectClosed(socket);
        });
    }

    @Test
    void wrongJsonTypesEscapesAndTruncatedTokenReject() throws Exception {
        runGuest((socket, token) -> {
            write(socket, ascii("CONNECT {\"auth_token\":7}\r\n"));
            expectClosed(socket);
        });
        runGuest((socket, token) -> {
            write(socket, ascii("CONNECT {\"auth_token\":\"" +
                    token.substring(0, 63) + "\"}\r\n"));
            expectClosed(socket);
        });
        runGuest((socket, token) -> {
            write(socket, ascii("CONNECT {\"auth_token\":\"" +
                    token.substring(0, 8) + "\\u0061" + token.substring(8) + "\"}\r\n"));
            expectClosed(socket);
        });
        runGuest((socket, token) -> {
            write(socket, ascii("CONNECT {\"auth_token\":\"" + token +
                    "\",\"verbose\":\"false\"}\r\n"));
            expectClosed(socket);
        });
    }

    @Test
    void noSubBeforeAuthenticationAndPingNeverAuthenticates() throws Exception {
        runGuest((socket, token) -> {
            write(socket, ascii("SUB orders.* 1\r\n"));
            expectClosed(socket);
        });
        runGuest((socket, token) -> {
            write(socket, ascii("PING\r\n"));
            assertEquals("PONG", line(socket.getInputStream()));
            write(socket, ascii("SUB orders.* 1\r\n"));
            expectClosed(socket);
        });
    }

    @Test
    void exactTokenIsNotEnoughWhenConnectIsMalformed() throws Exception {
        runGuest((socket, token) -> {
            write(socket, ascii("CONNECT {\"auth_token\":\"" + token + "\"}\n"));
            socket.shutdownOutput();
            expectClosed(socket);
        });
        runGuest((socket, token) -> {
            write(socket, ascii("CONNECT {\"auth_token\":\"" + token));
            socket.shutdownOutput();
            expectClosed(socket);
        });
        runGuest((socket, token) -> {
            write(socket, ascii("CONNECT {\"auth_token\":\"" + token +
                    "\"}\r\nCONNECT {\"auth_token\":\"" + token + "\"}\r\n"));
            expectClosed(socket);
        });
    }
}
