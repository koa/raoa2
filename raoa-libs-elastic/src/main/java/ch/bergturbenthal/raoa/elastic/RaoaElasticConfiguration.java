package ch.bergturbenthal.raoa.elastic;

import ch.bergturbenthal.raoa.elastic.repository.AlbumDataRepository;
import ch.bergturbenthal.raoa.elastic.repository.SyncAlbumDataEntryRepository;
import ch.bergturbenthal.raoa.elastic.service.impl.ElasticSearchDataViewService;
import ch.bergturbenthal.raoa.libs.RaoaLibConfiguration;
import lombok.extern.slf4j.Slf4j;
import org.eclipse.jgit.lib.ObjectId;
import org.springframework.boot.elasticsearch.autoconfigure.ElasticsearchProperties;
import org.springframework.boot.context.properties.EnableConfigurationProperties;
import org.springframework.context.annotation.Bean;
import org.springframework.context.annotation.ComponentScan;
import org.springframework.context.annotation.Configuration;
import org.springframework.context.annotation.Import;
import org.springframework.core.convert.converter.Converter;
import org.springframework.data.convert.Jsr310Converters;
import org.springframework.data.convert.ReadingConverter;
import org.springframework.data.convert.WritingConverter;
import org.springframework.data.elasticsearch.core.convert.ElasticsearchConverter;
import org.springframework.data.elasticsearch.core.convert.ElasticsearchCustomConversions;
import org.springframework.data.elasticsearch.core.convert.MappingElasticsearchConverter;
import org.springframework.data.elasticsearch.core.mapping.SimpleElasticsearchMappingContext;
import org.springframework.data.elasticsearch.repository.config.EnableElasticsearchRepositories;
import org.springframework.data.elasticsearch.repository.config.EnableReactiveElasticsearchRepositories;

import java.time.Instant;
import java.util.stream.Collectors;
import java.util.stream.Stream;

@Slf4j
@Configuration
@EnableReactiveElasticsearchRepositories(basePackageClasses = AlbumDataRepository.class)
@EnableElasticsearchRepositories(basePackageClasses = SyncAlbumDataEntryRepository.class)
@Import({ RaoaLibConfiguration.class })
@ComponentScan(basePackageClasses = ElasticSearchDataViewService.class)
@EnableConfigurationProperties({ ElasticsearchProperties.class, PeerProperties.class })
public class RaoaElasticConfiguration {

    @Bean
    public ElasticsearchCustomConversions elasticsearchCustomConversions() {
        Jsr310Converters.getConvertersToRegister();
        return new ElasticsearchCustomConversions(Stream.concat(
                Stream.of(new ObjectIdToString(), new StringToObjectId(), new InstantLongWriter(),
                        new InstantLongReader(), new InstantIntegerReader(), new InstantDoubleReader()),
                Jsr310Converters.getConvertersToRegister().stream()).collect(Collectors.toList()));
    }

    @Bean
    ElasticsearchConverter elasticsearchConverter(SimpleElasticsearchMappingContext mappingContext,
            ElasticsearchCustomConversions customConversions) {
        final MappingElasticsearchConverter mappingElasticsearchConverter = new MappingElasticsearchConverter(
                mappingContext);
        mappingElasticsearchConverter.setConversions(customConversions);

        return mappingElasticsearchConverter;
    }

    @WritingConverter
    static class ObjectIdToString implements Converter<ObjectId, String> {

        @Override
        public String convert(final ObjectId source) {
            return source.name();
        }
    }

    @ReadingConverter
    static class StringToObjectId implements Converter<String, ObjectId> {

        @Override
        public ObjectId convert(final String source) {
            return ObjectId.fromString(source);
        }
    }

    /**
     * The fields of an instant are mapped as numbers (epoch milliseconds) in the existing indices. The JSON mapper of
     * Spring Data Elasticsearch 6 (Jackson 3) would write an instant as an ISO text, which these fields refuse.
     */
    @WritingConverter
    static class InstantLongWriter implements Converter<Instant, Long> {

        @Override
        public Long convert(final Instant source) {
            return source.toEpochMilli();
        }
    }

    @ReadingConverter
    static class InstantLongReader implements Converter<Long, Instant> {

        @Override
        public Instant convert(final Long source) {
            return Instant.ofEpochMilli(source);
        }
    }

    @ReadingConverter
    static class InstantIntegerReader implements Converter<Integer, Instant> {

        @Override
        public Instant convert(final Integer source) {
            return Instant.ofEpochSecond(source);
        }
    }

    @ReadingConverter
    static class InstantDoubleReader implements Converter<Double, Instant> {

        @Override
        public Instant convert(final Double source) {
            return Instant.ofEpochMilli(Math.round(source * 1000.0));
        }
    }
}
