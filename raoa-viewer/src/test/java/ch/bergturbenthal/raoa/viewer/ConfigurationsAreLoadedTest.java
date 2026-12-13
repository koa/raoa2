package ch.bergturbenthal.raoa.viewer;

import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.Arrays;
import org.springframework.context.annotation.Import;
import org.junit.jupiter.api.Test;

/** The component scan of the application does not reach the root package: configurations are imported by name. */
class ConfigurationsAreLoadedTest {
    @Test
    void theLoginConfigurationsAreImported() {
        final Import imports = RaoaViewerApplication.class.getAnnotation(Import.class);
        final var classes = Arrays.asList(imports.value());
        assertTrue(classes.contains(AuthProvidersConfig.class),
                "AuthProvidersConfig is not imported: only the default decoder with the keys of Google would run");
        assertTrue(classes.contains(LocalJwtConfig.class));
    }
}
