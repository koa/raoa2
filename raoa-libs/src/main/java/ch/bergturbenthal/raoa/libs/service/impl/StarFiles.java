package ch.bergturbenthal.raoa.libs.service.impl;

import ch.bergturbenthal.raoa.libs.service.GitAccess;
import ch.bergturbenthal.raoa.libs.service.Updater;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.Collection;
import java.util.Collections;
import java.util.SortedSet;
import java.util.TreeSet;
import java.util.UUID;
import java.util.regex.Pattern;
import java.util.stream.Collectors;
import lombok.extern.slf4j.Slf4j;
import org.eclipse.jgit.lib.ObjectLoader;
import reactor.core.publisher.Mono;
import reactor.util.retry.Retry;

/**
 * The stars of a user in an album: the file {@code .stars/<user id>.json} in the album, a sorted JSON array of the ids
 * of the starred entries (git object id of the file), one per line. A user without a star has no file. Each user has a
 * file of their own, so that the stars of one person never touch those of another one (also not when two instances
 * merge the album).
 */
@Slf4j
public final class StarFiles {
    public static final String DIRECTORY = ".stars";
    private static final Pattern ENTRY_ID = Pattern.compile("[0-9a-f]{40}");
    private static final Pattern FILENAME = Pattern.compile(
            Pattern.quote(DIRECTORY + "/") + "([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})\\.json");
    private static final ObjectMapper MAPPER = new ObjectMapper();

    private StarFiles() {
    }

    /** The path of the file of a user in the album. */
    public static String filename(final UUID user) {
        return DIRECTORY + "/" + user + ".json";
    }

    /** True for the path of a star file ({@code .stars/<uuid>.json}). */
    public static boolean isStarFile(final String path) {
        return FILENAME.matcher(path).matches();
    }

    /** True for a well formed entry id (40 lower case hex digits). */
    public static boolean isEntryId(final String id) {
        return id != null && ENTRY_ID.matcher(id).matches();
    }

    /**
     * The entry ids of a file. Anything that is no entry id is dropped (a file edited by hand); a file that is no JSON
     * array is refused.
     */
    public static SortedSet<String> parse(final byte[] content) {
        final JsonNode node;
        try {
            node = MAPPER.readTree(content);
        } catch (IOException e) {
            throw new IllegalArgumentException("Cannot read star file", e);
        }
        if (node == null || !node.isArray())
            throw new IllegalArgumentException("A star file must be a JSON array");
        final TreeSet<String> ids = new TreeSet<>();
        for (final JsonNode element : node) {
            final String id = element.asText("").toLowerCase();
            if (isEntryId(id))
                ids.add(id);
        }
        return Collections.unmodifiableSortedSet(ids);
    }

    /** The content of a file: sorted, one id per line, so that git can merge it line by line. */
    public static byte[] format(final Collection<String> ids) {
        final String lines = new TreeSet<>(ids).stream().map(id -> "  \"" + id + "\"")
                .collect(Collectors.joining(",\n"));
        return (lines.isEmpty() ? "[]\n" : "[\n" + lines + "\n]\n").getBytes(StandardCharsets.UTF_8);
    }

    /** The stars of a user in the album as of the current commit (empty if there is no file). */
    public static Mono<SortedSet<String>> read(final GitAccess album, final UUID user) {
        return album.readObject(filename(user)).map(ObjectLoader::getBytes).map(StarFiles::parse)
                .defaultIfEmpty(Collections.emptySortedSet());
    }

    /**
     * Adds and removes stars of a user and commits the file (deleted when no star is left). An id in both lists is
     * added. Without a change nothing is committed. A commit of someone else in between is a lock failure: the file is
     * read again and the change applied again. Returns the stars afterwards.
     */
    public static Mono<SortedSet<String>> update(final GitAccess album, final UUID user, final Collection<String> add,
            final Collection<String> remove, final Updater.CommitContext context) {
        for (final String id : add)
            if (!isEntryId(id))
                return Mono.error(new IllegalArgumentException("Not an entry id: " + id));
        return Mono.defer(() -> {
            // the tree is cached for a while: read what is in the repository now
            album.forgetCachedState();
            return read(album, user).flatMap(before -> {
                final TreeSet<String> after = new TreeSet<>(before);
                after.removeAll(remove);
                after.addAll(add);
                if (after.equals(before))
                    return Mono.just(before);
                return write(album, user, after, context).thenReturn(Collections.unmodifiableSortedSet(after));
            });
        }).retryWhen(Retry.backoff(3, Duration.ofMillis(250)).filter(StarFiles::isLockFailure)
                .onRetryExhaustedThrow((spec, signal) -> signal.failure()));
    }

    private static Mono<Boolean> write(final GitAccess album, final UUID user, final SortedSet<String> ids,
            final Updater.CommitContext context) {
        final String filename = filename(user);
        if (ids.isEmpty())
            return album.createUpdater()
                    .flatMap(updater -> updater.removeFile(filename).then(commit(updater, context, filename)));
        return Mono.using(() -> {
            final Path file = Files.createTempFile("stars", ".json");
            Files.write(file, format(ids));
            return file;
        }, file -> album.createUpdater()
                .flatMap(updater -> updater.importFile(file, filename, true).then(commit(updater, context, filename))),
                file -> {
                    try {
                        Files.deleteIfExists(file);
                    } catch (IOException e) {
                        log.warn("Cannot delete {}", file, e);
                    }
                });
    }

    private static Mono<Boolean> commit(final Updater updater, final Updater.CommitContext context,
            final String filename) {
        return updater.commit(context).flatMap(
                ok -> ok ? Mono.just(true) : Mono.error(new IllegalStateException("Cannot commit " + filename)));
    }

    private static boolean isLockFailure(final Throwable e) {
        return e instanceof IllegalStateException && e.getMessage() != null
                && e.getMessage().startsWith("Lock Failure");
    }
}
