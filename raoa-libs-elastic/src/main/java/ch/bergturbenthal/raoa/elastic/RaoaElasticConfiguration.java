package ch.bergturbenthal.raoa.elastic;

import ch.bergturbenthal.raoa.elastic.repository.AlbumDataRepository;
import ch.bergturbenthal.raoa.elastic.repository.SyncAlbumDataEntryRepository;
import ch.bergturbenthal.raoa.elastic.service.impl.ElasticSearchDataViewService;
import ch.bergturbenthal.raoa.libs.RaoaLibConfiguration;
import lombok.extern.slf4j.Slf4j;
import org.eclipse.jgit.lib.ObjectId;
import co.elastic.clients.transport.rest5_client.low_level.Rest5ClientBuilder;
import org.apache.hc.client5.http.impl.async.HttpAsyncClientBuilder;
import org.apache.hc.core5.http.Header;
import org.springframework.boot.elasticsearch.autoconfigure.ElasticsearchProperties;
import org.springframework.boot.elasticsearch.autoconfigure.Rest5ClientBuilderCustomizer;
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
@EnableConfigurationProperties({ ElasticsearchProperties.class })
public class RaoaElasticConfiguration {

    @Bean
    public ElasticsearchCustomConversions elasticsearchCustomConversions() {
        Jsr310Converters.getConvertersToRegister();
        return new ElasticsearchCustomConversions(Stream.concat(
                Stream.of(new ObjectIdToString(), new StringToObjectId(), new InstantLongWriter(),
                        new InstantLongReader(), new InstantIntegerReader(), new InstantDoubleReader()),
                Jsr310Converters.getConvertersToRegister().stream()).collect(Collectors.toList()));
    }

    /**
     * The 9.x client asks for the api of version 9 (<code>compatible-with=9</code> in Accept and Content-Type), which
     * Elasticsearch 8 refuses with a status 400 (seen as "[es/indices.exists] Expecting a response body"). Version 8 is
     * understood by Elasticsearch 8 and 9, so the cluster can be updated independently of the application.
     */
    @Bean
    Rest5ClientBuilderCustomizer elasticsearchCompatibleWithEight() {
        return new Rest5ClientBuilderCustomizer() {
            @Override
            public void customize(final Rest5ClientBuilder builder) {
            }

            @Override
            public void customize(final HttpAsyncClientBuilder builder) {
                builder.addRequestInterceptorLast((request, entity, context) -> {
                    for (final String name : new String[] { "Accept", "Content-Type" }) {
                        final Header header = request.getFirstHeader(name);
                        if (header != null && header.getValue().contains("compatible-with=9"))
                            request.setHeader(name,
                                    header.getValue().replace("compatible-with=9", "compatible-with=8"));
                    }
                });
            }
        };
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
