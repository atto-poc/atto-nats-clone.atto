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

/**
 * Real Atto subject-matcher semantic regression. No Java broker, no host
 * routing implementation, and no synthetic benchmark throughput claim.
 */
final class AttoNatsSubjectMatchGuestTest {
    private static final String SUBJECTS_BLOB =
            "538a98c2ec79a4d859cd41ac6b85fde9f62e6869";
    private static final String CONTRACT_BLOB =
            "88bb9f1a578e8b5494df2fd9d459d54e13eb6cb4";

    private static String checkedBody(String file, String expected) throws Exception {
        byte[] bytes = Files.readAllBytes(Path.of("guest/atto-nats", file));
        MessageDigest digest = MessageDigest.getInstance("SHA-1");
        digest.update(("blob " + bytes.length + "\0").getBytes(StandardCharsets.US_ASCII));
        digest.update(bytes);
        assertEquals(expected, HexFormat.of().formatHex(digest.digest()),
                "must run exact canonical Atto guest source: " + file);
        String source = new String(bytes, StandardCharsets.UTF_8);
        assertTrue(source.startsWith("use namespace "));
        return source.substring(source.indexOf('\n') + 1);
    }

    @Test
    void actualAttoGuestMatchesWildcardsAndRejectsMalformedTokens() throws Exception {
        String subjects = checkedBody("subjects.atto", SUBJECTS_BLOB);
        String contract = checkedBody("subject_match_contract.atto", CONTRACT_BLOB);
        String joined = "use namespace core;\n" + subjects + "\n" + contract;
        assertDoesNotThrow(() -> OresCompiler.parseAndTypeCheck(joined));
        ByteArrayOutputStream output = new ByteArrayOutputStream();
        ByteArrayOutputStream errors = new ByteArrayOutputStream();
        try (Context ctx = Context.newBuilder(OresLanguage.ID)
                .allowAllAccess(false).out(output).err(errors).build()) {
            ctx.eval(Source.newBuilder(OresLanguage.ID, joined,
                    "atto-nats-subject-match-contract.atto")
                    .mimeType(OresLanguage.MIME_TYPE).build());
        }
        assertEquals("ATTO_SUBJECT_MATCH_EXECUTED_PASS",
                output.toString(StandardCharsets.UTF_8).trim(),
                "the actual Atto guest must execute and signal semantic success");
    }
}
