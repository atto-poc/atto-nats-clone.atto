package dev.oreslang;

import dev.oreslang.compiler.OresCompiler;
import dev.oreslang.runtime.ExecutionProfile;
import dev.oreslang.runtime.IsolatePolicy;
import dev.oreslang.runtime.LinkedProgramRunner;
import java.io.ByteArrayOutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.util.HexFormat;
import java.util.Set;
import org.junit.jupiter.api.Test;
import static org.junit.jupiter.api.Assertions.*;

/**
 * Test the real Atto helper source in a real compiler/guest, NOT a Java decoder.
 * Requires a trusted, already-authorized GraalVM compiler checkout. No source
 * can be silently replaced: the Git blob digest must equal this pin.
 */
final class AttoNatsWireBoundsGuestTest {
    private static final String EXPECTED_SOURCE_BLOB = "434151db8e2adfd36c023088e149ec129a6202c5";

    @Test void actualAttoGuestVerifiesBinaryBoundsAndNegativeCases() throws Exception {
        Path originalPath = Path.of("guest/atto-nats/wire_bounds.atto");
        byte[] original = Files.readAllBytes(originalPath);
        MessageDigest sha = MessageDigest.getInstance("SHA-1");
        sha.update(("blob " + original.length + "\0").getBytes(StandardCharsets.US_ASCII));
        sha.update(original);
        assertEquals(EXPECTED_SOURCE_BLOB, HexFormat.of().formatHex(sha.digest()),
                "must execute the exact application-owned Atto wire helper blob");
        String source = new String(original, StandardCharsets.UTF_8);
        assertTrue(source.startsWith("use namespace net;\n"));
        // No reimplementation in Java: run actual Atto helper functions with
        // adversarial test values inside the language guest.
        String checks = """
                
                pub routine main(): void {
                  if parse_bounded_payload_length([49,48,52,56,53,55,54], 1048576) != 1048576 then
                    stdio.println("BAD:limit"); return;
                  fi
                  if parse_bounded_payload_length([48,48,48,49], 1048576) != 1 then
                    stdio.println("BAD:leading-zero"); return;
                  fi
                  if parse_bounded_payload_length([48], 0) != 0 then
                    stdio.println("BAD:zero"); return;
                  fi
                  if parse_bounded_payload_length([], 1048576) != -1 then
                    stdio.println("BAD:empty"); return;
                  fi
                  if parse_bounded_payload_length([49,48,52,56,53,55,55], 1048576) != -1 then
                    stdio.println("BAD:overflow-limit"); return;
                  fi
                  if parse_bounded_payload_length([57,57,57,57,57,57,57,57,57,57], 1048576) != -1 then
                    stdio.println("BAD:overflow"); return;
                  fi
                  if parse_bounded_payload_length([45,49], 1048576) != -1 then
                    stdio.println("BAD:negative"); return;
                  fi
                  if parse_bounded_payload_length([49,32,50], 1048576) != -1 then
                    stdio.println("BAD:space"); return;
                  fi
                  if parse_bounded_payload_length([49,255], 1048576) != -1 then
                    stdio.println("BAD:high-byte"); return;
                  fi
                  if !valid_binary_pub_body([0,255,13,10], 2) then
                    stdio.println("BAD:binary"); return;
                  fi
                  if valid_binary_pub_body([0,255,13,10], 1) then
                    stdio.println("BAD:wrong-size"); return;
                  fi
                  if valid_binary_pub_body([65,13,0], 1) then
                    stdio.println("BAD:terminator"); return;
                  fi
                  if !valid_binary_pub_body([13,10], 0) then
                    stdio.println("BAD:empty-pub"); return;
                  fi
                  if !valid_hpub_dimensions(12, 12) or
                     valid_hpub_dimensions(13, 12) or
                     valid_hpub_dimensions(11, 12) then
                    stdio.println("BAD:hpub"); return;
                  fi
                  if !valid_ascii_control_bytes([80,73,78,71]) or
                     valid_ascii_control_bytes([80,10,71]) or
                     valid_ascii_control_bytes([80,255,71]) then
                    stdio.println("BAD:control"); return;
                  fi
                  if bounded_control_line_end([80,73,78,71,13,10,0,255]) != 4 then
                    stdio.println("BAD:pipelined-bytes"); return;
                  fi
                  if bounded_control_line_end([80,73,78,71,13]) != -1 then
                    stdio.println("BAD:fragmented-cr"); return;
                  fi
                  if bounded_control_line_end([80,10,71]) != -2 or
                     bounded_control_line_end([80,13,88]) != -2 then
                    stdio.println("BAD:bad-terminator"); return;
                  fi
                  stdio.println("ATTO_GUEST_EXECUTED:core-wire-bounds");
                  return;
                }
                """;
        Path executable = Files.createTempFile(originalPath.getParent(),
                "wire-bounds-executed-", ".atto");
        try {
            Files.writeString(executable, source + checks, StandardCharsets.UTF_8);
            OresCompiler.parseAndTypeCheck(source + checks);
            ByteArrayOutputStream stdout = new ByteArrayOutputStream();
            ByteArrayOutputStream stderr = new ByteArrayOutputStream();
            LinkedProgramRunner.run(executable, IsolatePolicy.developer(),
                    ExecutionProfile.serverJit(), Set.of(), System.getenv(), stdout, stderr);
            assertEquals("ATTO_GUEST_EXECUTED:core-wire-bounds",
                    stdout.toString(StandardCharsets.UTF_8).trim(),
                    "real Atto guest did not complete: " + stderr);
        } finally {
            Files.deleteIfExists(executable);
        }
    }
}
