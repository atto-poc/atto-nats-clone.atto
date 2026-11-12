package dev.oreslang;

import dev.oreslang.compiler.OresCompiler;
import java.io.ByteArrayOutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.util.HexFormat;
import org.graalvm.polyglot.Context;
import org.graalvm.polyglot.Source;
import org.junit.jupiter.api.Test;
import static org.junit.jupiter.api.Assertions.*;

/** Execute canonical, pre-tokenized native Atto matching source. */
final class AttoNatsPretokenizedMatchGuestTest {
    private static final String CORE_SHA =
            "1363e61ae08a1f960157345c33010cc0ebfc7068";
    private static final String GUEST_SHA =
            "3923f6c2f7d72c652cec0b76c6bef3b04c37ee09";

    private static String checkedBody(String file, String namespace, String expected) throws Exception {
        byte[] bytes = Files.readAllBytes(Path.of("guest/atto-nats", file));
        MessageDigest digest = MessageDigest.getInstance("SHA-1");
        digest.update(("blob " + bytes.length + "\0").getBytes(StandardCharsets.US_ASCII));
        digest.update(bytes);
        assertEquals(expected, HexFormat.of().formatHex(digest.digest()));
        String source = new String(bytes, StandardCharsets.UTF_8);
        assertTrue(source.startsWith("use namespace " + namespace + ";\n"));
        return source.substring(source.indexOf('\n') + 1);
    }

    @Test
    void realGuestMatchesPrevalidatedNatsTokensWithoutResplitting() throws Exception {
        String core = checkedBody("pretokenized_subjects.atto", "core", CORE_SHA);
        String guest = checkedBody("pretokenized_nats_match.atto", "guest", GUEST_SHA);
        String joined = "use namespace core;\n" + core + "\n" + guest;
        assertDoesNotThrow(() -> OresCompiler.parseAndTypeCheck(joined));
        ByteArrayOutputStream stdout = new ByteArrayOutputStream();
        ByteArrayOutputStream stderr = new ByteArrayOutputStream();
        try (Context ctx = Context.newBuilder(OresLanguage.ID)
                .allowAllAccess(false).out(stdout).err(stderr).build()) {
            ctx.eval(Source.newBuilder(OresLanguage.ID, joined,
                    "atto-nats-pretokenized-match.atto")
                    .mimeType(OresLanguage.MIME_TYPE).build());
        }
        assertEquals("ATTO_NATS_TOKEN_MATCH_PASS",
                stdout.toString(StandardCharsets.UTF_8).trim());
        assertEquals("", stderr.toString(StandardCharsets.UTF_8).trim());
    }
}
