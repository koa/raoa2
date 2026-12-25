package ch.bergturbenthal.raoa.elastic.model.test;

import ch.bergturbenthal.raoa.elastic.model.Group;
import ch.bergturbenthal.raoa.libs.util.StoredJson;
import com.fasterxml.jackson.databind.SerializationFeature;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.ObjectReader;
import java.io.IOException;
import java.util.Collections;
import lombok.extern.slf4j.Slf4j;
import org.junit.jupiter.api.Assertions;
import org.junit.jupiter.api.Test;
import org.springframework.core.io.ClassPathResource;

@Slf4j
class TestLoadGroup {
    @Test
    void testLoadGroup() throws IOException {
        final ObjectMapper objectMapper = StoredJson.mapper().enable(SerializationFeature.INDENT_OUTPUT).build();

        final ObjectReader groupReader = objectMapper.readerFor(Group.class);
        // final ObjectWriter groupWriter = objectMapper.writerFor(Group.class);

        final Group group = groupReader.readValue(new ClassPathResource("group.json").getInputStream());
        Assertions.assertEquals(group.getLabels(), Collections.singletonMap("fnch-competitor-id", "225856"));
    }
}
