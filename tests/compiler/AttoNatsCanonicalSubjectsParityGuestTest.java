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
 * Real Java/Graal Atto guest over exactly the SAME AttoNATS function
 * definitions and guest blob as the LLVM native subjects O0/O2 gate.
 * No host-side subject predicate or fake native execution.
 */
final class AttoNatsCanonicalSubjectsParityGuestTest {
    static final String CANONICAL_SUBJECTS_BLOB =
            "538a98c2ec79a4d859cd41ac6b85fde9f62e6869";
    static final String NATIVE_AND_JAVA_GUEST_BLOB =
            "36a1945e5d100225f36d46728157414e55eea0b3";
    static final String EXPECTED =
            "ATTO_NATS_CANONICAL_SUBJECTS_LLVM_NATIVE_PASS";

    private static String checkedBody(String file, String namespace, String expected)
            throws Exception {
        byte[] bytes = Files.readAllBytes(Path.of("guest/atto-nats", file));
        MessageDigest digest = MessageDigest.getInstance("SHA-1");
        digest.update(("blob " + bytes.length + "\0").getBytes(StandardCharsets.US_ASCII));
        digest.update(bytes);
        assertEquals(expected, HexFormat.of().formatHex(digest.digest()),
                "unmodified cross-backend Atto Git blob: " + file);
        String text = new String(bytes, StandardCharsets.UTF_8);
        assertTrue(text.startsWith("use namespace " + namespace + ";\n"),
                "guest namespace header must be canonical");
        return text.substring(text.indexOf('\n') + 1);
    }

    @Test
    void canonicalSubjectValidatorMatchesNativeLlvmInputAndOutput() throws Exception {
        String canonical = checkedBody("subjects.atto", "core", CANONICAL_SUBJECTS_BLOB);
        String guest = checkedBody("native_subjects_guest.atto", "guest",
                NATIVE_AND_JAVA_GUEST_BLOB);
        // The current Java frontend uses 'namespace core;' at source root.\n        // The legacy input headers remain byte-exact in their original files.\n        // LLVM's current gate
        // removes only the two already-verified namespace headers, so the
        // body of every function and the bounded guest is identical.
        String joined = "namespace core;\n" + canonical + "\n" + guest;
        assertDoesNotThrow(() -> OresCompiler.parseAndTypeCheck(joined));
        ByteArrayOutputStream stdout = new ByteArrayOutputStream();
        ByteArrayOutputStream stderr = new ByteArrayOutputStream();
        try (Context ctx = Context.newBuilder(OresLanguage.ID)
                .allowAllAccess(false).out(stdout).err(stderr).build()) {
            ctx.eval(Source.newBuilder(OresLanguage.ID, joined,
                    "atto-nats-canonical-subjects-parity.atto")
                    .mimeType(OresLanguage.MIME_TYPE).build());
        }
        assertEquals(EXPECTED, stdout.toString(StandardCharsets.UTF_8).trim(),
                "actual Java/Graal Atto guest output must equal LLVM's native receipt");
        assertEquals("", stderr.toString(StandardCharsets.UTF_8).trim(),
                "guest may not hide runtime diagnostics");
    }
}
