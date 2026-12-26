package ch.bergturbenthal.raoa.elastic.service.impl;

import ch.bergturbenthal.raoa.elastic.model.AlbumEntryData;
import ch.bergturbenthal.raoa.elastic.repository.AlbumDataEntryRepository;
import ch.bergturbenthal.raoa.libs.service.GitAccess;
import ch.bergturbenthal.raoa.libs.service.impl.StarFiles;
import java.util.Collection;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.function.Function;
import lombok.extern.slf4j.Slf4j;
import org.eclipse.jgit.lib.ObjectId;
import org.eclipse.jgit.lib.ObjectLoader;
import org.eclipse.jgit.treewalk.filter.PathFilter;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.data.elasticsearch.client.elc.ReactiveElasticsearchTemplate;
import org.springframework.data.elasticsearch.core.document.Document;
import org.springframework.stereotype.Service;
import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;

/**
 * The stars of the album files ({@link StarFiles}) in the index: {@code AlbumEntryData.starredBy}. The files are the
 * truth, the index is there to find the starred entries of a person over all albums.
 * <p>
 * The field is added to the mapping of the existing index before the first star is written ({@link #ensureMapping()},
 * only this field: the rest of the mapping stays as it is). Without it Elasticsearch would guess the type of the field
 * from the first document (text) and the term queries would find nothing.
 */
@Slf4j
@Service
public class StarIndex {
    static final String FIELD = "starredBy";
    private final AlbumDataEntryRepository entryRepository;
    private final Function<Document, Mono<Boolean>> putMapping;
    private final AtomicBoolean mapped = new AtomicBoolean(false);

    @Autowired
    public StarIndex(final AlbumDataEntryRepository entryRepository, final ReactiveElasticsearchTemplate template) {
        this(entryRepository, mapping -> template.indexOps(AlbumEntryData.class).putMapping(Mono.just(mapping)));
    }

    StarIndex(final AlbumDataEntryRepository entryRepository, final Function<Document, Mono<Boolean>> putMapping) {
        this.entryRepository = entryRepository;
        this.putMapping = putMapping;
    }

    /** Puts the field into the mapping of the index of the entries (once per process; tried again after a failure). */
    public Mono<Void> ensureMapping() {
        if (mapped.get())
            return Mono.empty();
        final Document mapping = Document.from(Map.of("properties", Map.of(FIELD, Map.of("type", "keyword"))));
        return putMapping.apply(mapping).doOnNext(ok -> {
            if (ok)
                mapped.set(true);
            else
                log.warn("The index did not take the mapping of {}", FIELD);
        }).then();
    }

    /** Who starred what: entry id → users, from all star files of the album. */
    public static Mono<Map<ObjectId, Set<UUID>>> readStars(final GitAccess album) {
        return album.listFiles(PathFilter.create(StarFiles.DIRECTORY))
                .filter(file -> StarFiles.isStarFile(file.getNameString()))
                .flatMap(file -> album.readObject(file.getFileId()).map(ObjectLoader::getBytes).map(content -> {
                    final String name = file.getNameString();
                    final UUID user = UUID.fromString(
                            name.substring(StarFiles.DIRECTORY.length() + 1, name.length() - ".json".length()));
                    return Map.entry(user, StarFiles.parse(content));
                }).onErrorResume(ex -> {
                    log.warn("Ignore the unreadable {}", file.getNameString(), ex);
                    return Mono.empty();
                })).collect(HashMap<ObjectId, Set<UUID>>::new, (result, stars) -> {
                    for (final String id : stars.getValue())
                        result.computeIfAbsent(ObjectId.fromString(id), k -> new HashSet<>()).add(stars.getKey());
                });
    }

    /**
     * Brings the stars of all entries of the album in the index in step with its star files (the poller, after it
     * processed a new version: synchronized or merged stars, and entries the media processor wrote anew without them).
     * Returns the number of changed entries.
     */
    public Mono<Long> syncAlbum(final UUID albumId, final GitAccess album) {
        // first the index, then the files as they are now (not the tree that the access keeps for 20 s): the viewer
        // commits a star before it writes it to the index, so every star in the entries read is in the files read
        // afterwards. With a cached tree a star of a moment ago was taken away again.
        return entryRepository.findByAlbumId(albumId).collectList().flatMap(entries -> {
            album.forgetCachedState();
            return readStars(album).flatMap(stars -> {
                final Flux<AlbumEntryData> changed = Flux.fromIterable(entries)
                        .filter(entry -> !Objects.equals(nonNull(entry.getStarredBy()),
                                stars.getOrDefault(entry.getEntryId(), Set.of())))
                        .map(entry -> entry.toBuilder().starredBy(stars.get(entry.getEntryId())).build());
                return ensureMapping().then(entryRepository.saveAll(changed).count());
            });
        });
    }

    /**
     * Writes the stars of one user after a change (the viewer, right after {@code setStars}, so that the person finds
     * the stars at once): the entries named in {@code changed} get the user or lose them, as {@code starred} says.
     */
    public Mono<Long> updateUser(final UUID albumId, final UUID user, final Set<String> starred,
            final Collection<String> changed) {
        final Flux<AlbumEntryData> updated = Flux.fromIterable(new HashSet<>(changed)).filter(StarFiles::isEntryId)
                .flatMap(id -> entryRepository
                        .findById(AlbumEntryData.createDocumentId(albumId, ObjectId.fromString(id))))
                .flatMap(entry -> {
                    final Set<UUID> before = nonNull(entry.getStarredBy());
                    final Set<UUID> after = new HashSet<>(before);
                    if (starred.contains(entry.getEntryId().name()))
                        after.add(user);
                    else
                        after.remove(user);
                    return after.equals(before) ? Mono.empty() : Mono.just(entry.toBuilder().starredBy(after).build());
                });
        return ensureMapping().then(entryRepository.saveAll(updated).count());
    }

    private static Set<UUID> nonNull(final Set<UUID> users) {
        return users == null ? Set.of() : users;
    }
}
