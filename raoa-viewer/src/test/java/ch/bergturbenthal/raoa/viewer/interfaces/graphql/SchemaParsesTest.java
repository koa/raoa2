package ch.bergturbenthal.raoa.viewer.interfaces.graphql;

import graphql.schema.idl.SchemaParser;
import graphql.schema.idl.TypeDefinitionRegistry;
import org.junit.jupiter.api.Test;

import java.io.InputStreamReader;
import java.io.Reader;
import java.nio.charset.StandardCharsets;

import static org.junit.jupiter.api.Assertions.assertTrue;

class SchemaParsesTest {
    @Test
    void theSchemaHasTheLinkMutations() throws Exception {
        try (Reader reader = new InputStreamReader(getClass().getResourceAsStream("/graphql/schema.graphqls"),
                StandardCharsets.UTF_8)) {
            final TypeDefinitionRegistry registry = new SchemaParser().parse(reader);
            assertTrue(registry.getType("AuthenticationChangeResult").isPresent());
            assertTrue(registry.getType("AuthenticationChangeError").isPresent());
        }
    }
}
