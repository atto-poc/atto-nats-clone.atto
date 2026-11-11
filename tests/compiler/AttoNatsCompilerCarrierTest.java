package dev.oreslang;

import dev.oreslang.compiler.OresCompiler;
import dev.oreslang.runtime.ExecutionProfile;
import dev.oreslang.runtime.IsolatePolicy;
import dev.oreslang.runtime.LinkedProgramRunner;
import org.junit.jupiter.api.Test;
import java.io.ByteArrayOutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Set;
import static org.junit.jupiter.api.Assertions.assertEquals;

/** Executed AttoNATS source, not a fake Java actor or source-only model. */
final class AttoNatsCompilerCarrierTest {
    private static String actualGuest(String sourceName) throws Exception {
        Path path = Path.of("guest/atto-nats", sourceName);
        String source = Files.readString(path);
        OresCompiler.parseAndTypeCheck(source);
        ByteArrayOutputStream stdout = new ByteArrayOutputStream();
        ByteArrayOutputStream stderr = new ByteArrayOutputStream();
        LinkedProgramRunner.run(path, IsolatePolicy.developer(),
                ExecutionProfile.serverJit(), Set.of(), System.getenv(), stdout, stderr);
        return stdout.toString(StandardCharsets.UTF_8).trim();
    }

    @Test void ordinaryGuestExecutes() throws Exception {
        assertEquals("ATTO_GUEST_EXECUTED:ordinary-main",
                actualGuest("ordinary_guest.atto"));
    }

    @Test void stateCriticalActorTurnExecutesAndJoins() throws Exception {
        assertEquals("ATTO_GUEST_EXECUTED:state-critical",
                actualGuest("actor_state_critical.atto"));
    }
}
