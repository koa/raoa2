package ch.bergturbenthal.raoa.libs.util;

import com.fasterxml.jackson.databind.DeserializationFeature;
import com.fasterxml.jackson.databind.MapperFeature;
import com.fasterxml.jackson.databind.json.JsonMapper;

/** The Jackson 2 settings of the json files kept in the repositories (album metadata, users, groups). */
public final class StoredJson {
    private StoredJson() {
    }

    /**
     * What {@code Jackson2ObjectMapperBuilder.json()} of Spring did (deprecated for removal in Spring 7): unknown
     * properties are ignored (a file written by a newer version stays readable), properties without a view are in every
     * view, and the modules on the class path are registered (jsr310 in the viewer and the coordinator).
     *
     * @return a builder to add settings to
     */
    public static JsonMapper.Builder mapper() {
        return JsonMapper.builder().disable(DeserializationFeature.FAIL_ON_UNKNOWN_PROPERTIES)
                .disable(MapperFeature.DEFAULT_VIEW_INCLUSION).findAndAddModules();
    }
}
