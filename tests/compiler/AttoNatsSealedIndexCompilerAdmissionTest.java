package dev.oreslang;

import dev.oreslang.compiler.OresCompiler;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.util.HexFormat;
import org.junit.jupiter.api.Test;
import static org.junit.jupiter.api.Assertions.*;

/**
 * Positive acceptance gate for native sealed-state Atto index compilation.
 * This is NOT fulfilled by source-only/Rust model tests or parser-only gates.
 * Requires the authenticated actor-state runtime lowering from Java #2332.
 */
final class AttoNatsSealedIndexCompilerAdmissionTest {
    private static final String INDEX_BLOB =
            "0bb7383afc99be8f518ebc282be001cff3874923";
    private static final String SUBJECTS_BLOB =
            "538a98c2ec79a4d859cd41ac6b85fde9f62e6869";

    private static String checkedSource(String path, String expected) throws Exception {
        byte[] bytes = Files.readAllBytes(Path.of(path));
        MessageDigest digest = MessageDigest.getInstance("SHA-1");
        digest.update(("blob " + bytes.length + "\0").getBytes(StandardCharsets.US_ASCII));
        digest.update(bytes);
        assertEquals(expected, HexFormat.of().formatHex(digest.digest()),
                "exact canonical Atto source Git blob required: " + path);
        String source = new String(bytes, StandardCharsets.UTF_8);
        assertTrue(source.startsWith("use namespace core;\n"));
        return source.substring(source.indexOf('\n') + 1);
    }

    @Test
    void nativeSealedIndexWithCanonicalSubjectValidatorTypechecks() throws Exception {
        String subjects = checkedSource(
                "guest/atto-nats/subjects.atto", SUBJECTS_BLOB);
        String index = checkedSource(
                "guest/atto-nats/sealed_subscription_index_v1.atto", INDEX_BLOB);
        assertTrue(index.contains("self.handle_state(critical[write]"));
        assertTrue(index.contains("self.handle_state(critical[read]"));
        assertTrue(index.contains("Deliberate default DENY"));

        String complete = "use namespace core;\n" + subjects + "\n" + index;
        assertDoesNotThrow(() -> OresCompiler.parseAndTypeCheck(complete),
                "requires authenticated native actor sealed-state compiler lowering");
    }
}
