package ch.bergturbenthal.raoa.elastic.model;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;

import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import org.junit.jupiter.api.Test;
import org.springframework.data.elasticsearch.core.convert.ElasticsearchCustomConversions;
import org.springframework.data.elasticsearch.core.convert.MappingElasticsearchConverter;
import org.springframework.data.elasticsearch.core.document.Document;
import org.springframework.data.elasticsearch.core.mapping.SimpleElasticsearchMappingContext;

class CommitJobTest {
    private final MappingElasticsearchConverter converter = converter();

    @Test
    void aJobStoredBeforeTheObjectIdsCanBeRead() {
        final UUID fileId = UUID.randomUUID();
        final Document stored = Document.from(Map.of("commitJobId", UUID.randomUUID().toString(), "currentPhase",
                "DONE", "totalStepCount", 0, "currentStep", 0, "files",
                List.of(Map.of("fileId", fileId.toString(), "filename", "a.jpg", "size", 12))));

        final CommitJob read = converter.read(CommitJob.class, stored);

        assertEquals(fileId, read.getFiles().get(0).getFileId());
        assertNull(read.getFiles().get(0).getObjectId());
    }

    @Test
    void theObjectIdIsWrittenAndReadBack() {
        final CommitJob job = CommitJob.builder().commitJobId(UUID.randomUUID()).currentPhase(CommitJob.State.DONE)
                .files(List.of(new CommitJob.ImportFile(UUID.randomUUID(), "a.jpg", 12,
                        "0123456789abcdef0123456789abcdef01234567")))
                .build();
        final Document document = Document.create();
        converter.write(job, document);

        final CommitJob read = converter.read(CommitJob.class, document);

        assertEquals("0123456789abcdef0123456789abcdef01234567", read.getFiles().get(0).getObjectId());
    }

    private static MappingElasticsearchConverter converter() {
        final var context = new SimpleElasticsearchMappingContext();
        final var conversions = new ElasticsearchCustomConversions(List.of());
        context.setSimpleTypeHolder(conversions.getSimpleTypeHolder());
        context.setInitialEntitySet(Set.of(CommitJob.class));
        context.afterPropertiesSet();
        final var converter = new MappingElasticsearchConverter(context);
        converter.setConversions(conversions);
        converter.afterPropertiesSet();
        return converter;
    }
}
