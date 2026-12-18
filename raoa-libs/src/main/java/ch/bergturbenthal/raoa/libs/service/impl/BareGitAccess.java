package ch.bergturbenthal.raoa.libs.service.impl;

import ch.bergturbenthal.raoa.libs.model.AlbumMeta;
import ch.bergturbenthal.raoa.libs.service.AsyncService;
import ch.bergturbenthal.raoa.libs.service.GitAccess;
import ch.bergturbenthal.raoa.libs.service.Updater;
import com.adobe.internal.xmp.XMPMeta;
import com.adobe.internal.xmp.XMPMetaFactory;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.ObjectWriter;
import io.micrometer.core.instrument.MeterRegistry;
import lombok.Cleanup;
import lombok.extern.slf4j.Slf4j;
import org.apache.commons.io.IOUtils;
import org.apache.tika.exception.TikaException;
import org.apache.tika.io.TikaInputStream;
import org.apache.tika.metadata.Metadata;
import org.apache.tika.parser.AutoDetectParser;
import org.apache.tika.sax.BodyContentHandler;
import org.eclipse.jgit.dircache.DirCache;
import org.eclipse.jgit.dircache.DirCacheBuildIterator;
import org.eclipse.jgit.dircache.DirCacheBuilder;
import org.eclipse.jgit.dircache.DirCacheEntry;
import org.eclipse.jgit.dircache.DirCacheIterator;
import org.eclipse.jgit.errors.MissingObjectException;
import org.eclipse.jgit.lib.AnyObjectId;
import org.eclipse.jgit.lib.CommitBuilder;
import org.eclipse.jgit.lib.Constants;
import org.eclipse.jgit.lib.FileMode;
import org.eclipse.jgit.lib.ObjectId;
import org.eclipse.jgit.lib.ObjectInserter;
import org.eclipse.jgit.lib.ObjectLoader;
import org.eclipse.jgit.lib.ObjectReader;
import org.eclipse.jgit.lib.ObjectStream;
import org.eclipse.jgit.lib.PersonIdent;
import org.eclipse.jgit.lib.Ref;
import org.eclipse.jgit.lib.RefUpdate;
import org.eclipse.jgit.lib.Repository;
import org.eclipse.jgit.revwalk.RevCommit;
import org.eclipse.jgit.revwalk.RevTree;
import org.eclipse.jgit.storage.file.FileRepositoryBuilder;
import org.eclipse.jgit.treewalk.TreeWalk;
import org.eclipse.jgit.treewalk.filter.TreeFilter;
import org.jetbrains.annotations.NotNull;
import org.springframework.http.converter.json.Jackson2ObjectMapperBuilder;
import org.xml.sax.SAXException;
import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;
import reactor.core.scheduler.Scheduler;
import reactor.function.TupleUtils;
import reactor.util.function.Tuples;
import reactor.util.retry.Retry;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.nio.CharBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.CharsetDecoder;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.DateTimeException;
import java.time.Duration;
import java.time.Instant;
import java.time.LocalDate;
import java.time.LocalDateTime;
import java.time.LocalTime;
import java.time.ZoneId;
import java.time.format.DateTimeFormatter;
import java.time.format.DateTimeParseException;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Optional;
import java.util.Set;
import java.util.TreeSet;
import java.util.UUID;
import java.util.concurrent.Callable;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.Function;
import java.util.stream.Collectors;

@Slf4j
public class BareGitAccess implements GitAccess {
    public static final String METADATA_FILENAME = ".raoa.json";
    private static final String MASTER_REF = "refs/heads/master";
    private static final Duration REPOSITORY_CACHE_TIME = Duration.ofSeconds(20);
    private static final ObjectWriter albumMetaWriter;
    private static final com.fasterxml.jackson.databind.ObjectReader albumMetaRader;

    static {
        final ObjectMapper objectMapper = Jackson2ObjectMapperBuilder.json().build();
        albumMetaRader = objectMapper.readerFor(AlbumMeta.class);
        albumMetaWriter = objectMapper.writerFor(AlbumMeta.class);
    }

    private final Mono<Repository> repository;
    private final Mono<AlbumMeta> albumMetaSupplier;
    /** The metadata as they are in the repository now (no short cache): the base of a change. */
    private final Mono<AlbumMeta> freshMetaSupplier;
    private final MeterRegistry meterRegistry;
    private final Path relativePath;
    private final AsyncService asyncService;
    // private final Scheduler processScheduler;
    private final AtomicReference<Mono<Ref>> cachedMasterRef = new AtomicReference<>();
    private final AtomicReference<Mono<RevTree>> cachedMasterTree = new AtomicReference<>();
    private final Mono<AlbumMeta> metaIfExists;

    private BareGitAccess(final Path path, final Path relativePath, final AsyncService asyncService,
            final Scheduler processScheduler, final MeterRegistry meterRegistry) {
        this.relativePath = relativePath;
        this.asyncService = asyncService;
        // this.processScheduler = processScheduler;
        this.meterRegistry = meterRegistry;

        repository = this.asyncService
                .asyncMono(() -> new FileRepositoryBuilder().setGitDir(path.toFile()).readEnvironment().build())
                .cache(REPOSITORY_CACHE_TIME);

        // deferred: `readObject` takes the cached ref and tree when it is called, so without `defer` they would be the
        // ones of the constructor and `forgetCachedState` would never reach the metadata
        final Mono<AlbumMeta> metaIfExistsUncached = Mono.defer(() -> readObject(METADATA_FILENAME))
                .flatMap(l -> createAsyncMonoOptional(() -> {
                    try (final ObjectStream src = l.openStream()) {
                        return Optional.of(albumMetaRader.<AlbumMeta> readValue(src));
                    } catch (MissingObjectException e) {
                        return Optional.empty();
                    }
                })).flatMap(data -> {
                    if (data.getAlbumId() == null) {
                        final AlbumMeta.AlbumMetaBuilder albumMetaBuilder = data.toBuilder();
                        final AlbumMeta updatedMeta = albumMetaBuilder.albumId(UUID.randomUUID()).build();
                        return writeNewMetadata(updatedMeta,
                                Updater.CommitContext.builder().message("set album id").build()).flatMap(Updater::close)
                                        .thenReturn(updatedMeta);
                    } else {
                        return Mono.just(data);
                    }
                });
        metaIfExists = metaIfExistsUncached.cache(Duration.ofMillis(100));
        freshMetaSupplier = metaIfExistsUncached.switchIfEmpty(Mono.defer(() -> createName().flatMap(name -> {
            final UUID uuid = UUID.randomUUID();
            final AlbumMeta newMetadata = AlbumMeta.builder().albumId(uuid).albumTitle(name).build();
            return writeNewMetadata(newMetadata, Updater.CommitContext.builder().message("create metadata").build())
                    .flatMap(Updater::close).thenReturn(newMetadata);
        }))).retryWhen(Retry.backoff(5, Duration.ofMillis(500)));
        albumMetaSupplier = freshMetaSupplier.cache(Duration.ofMillis(100));
    }

    public static BareGitAccess accessOf(Path path, final Path relativePath, AsyncService ioScheduler,
            final Scheduler processScheduler, MeterRegistry meterRegistry) {
        return new BareGitAccess(path, relativePath, ioScheduler, processScheduler, meterRegistry);
    }

    @NotNull
    private Mono<Updater> writeNewMetadata(final AlbumMeta newMetadata, Updater.CommitContext context) {
        return asyncService.asyncMono(() -> {
            final File newFile = File.createTempFile("metadata", ".json");
            albumMetaWriter.writeValue(newFile, newMetadata);
            return newFile;
        }).flatMap(tempFile -> createUpdater()
                .flatMap(u -> u.importFile(tempFile.toPath(), METADATA_FILENAME, true).map(l -> u))
                .flatMap(u -> u.commit(context).map(l -> u)).doFinally(signal -> tempFile.delete()));
    }

    @Override
    public Flux<GitFileEntry> listFiles(TreeFilter filter) {
        return Mono.zip(repository, masterTree()).flatMapMany(t -> {
            final Repository reps = t.getT1();
            final RevTree revTree = t.getT2();
            return asyncService.asyncFlux(consumer -> {
                try (ObjectReader objectReader = reps.newObjectReader()) {
                    TreeWalk tw = new TreeWalk(reps, objectReader);
                    tw.setFilter(filter);
                    tw.reset(new ObjectId[] { revTree.getId() });
                    tw.setRecursive(true);
                    while (tw.next()) {
                        final String nameString = tw.getPathString();
                        final FileMode fileMode = tw.getFileMode();
                        final ObjectId fileId = tw.getObjectId(0);
                        consumer.accept(new GitFileEntry(nameString, fileMode, fileId));
                    }
                }
            });
        });
    }

    @Override
    public Mono<ObjectLoader> readObject(AnyObjectId objectId) {

        return repository.map(Repository::getObjectDatabase).flatMap(db -> this.createAsyncMonoOptional(() -> {
            try {
                return Optional.of(db.open(objectId));
            } catch (MissingObjectException ex) {
                return Optional.empty();
            }
        }));
        // .log("read " + objectId);
    }

    @Override
    public Mono<String> filenameOfObject(AnyObjectId objectId) {
        return Mono.zip(repository, masterTree())
                .flatMap(TupleUtils.function((rep, tree) -> asyncService.asyncMonoOptional(() -> {
                    final TreeWalk tw = new TreeWalk(rep);

                    tw.setFilter(new TreeFilter() {
                        @Override
                        public boolean include(final TreeWalk walker) {
                            return walker.getObjectId(0).equals(objectId);
                        }

                        @Override
                        public boolean shouldBeRecursive() {
                            return true;
                        }

                        @Override
                        public TreeFilter clone() {
                            return this;
                        }
                    });
                    tw.reset(tree);
                    tw.setRecursive(false);
                    if (tw.next()) {
                        return Optional.of(tw.getPathString());
                    } else
                        return Optional.empty();
                })));
    }

    private <T> Mono<T> createAsyncMonoOptional(Callable<Optional<T>> callable) {
        return asyncService.asyncMono(callable).filter(Optional::isPresent).map(Optional::get);
    }

    @Override
    public Mono<ObjectLoader> readObject(String filename) {
        return Mono.zip(repository, masterTree()).flatMap(t -> this.createAsyncMonoOptional(() -> {
            try {
                final Repository rep = t.getT1();
                final RevTree tree = t.getT2();
                final TreeWalk treeWalk = TreeWalk.forPath(rep, filename, tree);
                if (treeWalk == null) {
                    return Optional.empty();
                }
                final ObjectId objectId = treeWalk.getObjectId(0);
                final ObjectLoader objectLoader = rep.getObjectDatabase().open(objectId, Constants.OBJ_BLOB);
                return Optional.of(objectLoader);
            } catch (MissingObjectException e) {
                return Optional.empty();
            }
        }))
        // .log("read " + filename)
        // .publishOn(processScheduler)
        ;
    }

    private Mono<RevTree> masterTree() {
        return cachedMasterTree.updateAndGet(treeMono -> Objects.requireNonNullElseGet(treeMono,
                () -> findMasterRef().flatMap(this::readTree).cache(REPOSITORY_CACHE_TIME)));
    }

    private Mono<RevTree> readTree(final Ref ref) {
        // log.info("Read tree " + ref + " at " + relativePath);
        return repository.flatMap(r -> asyncService.asyncMono(() -> r.parseCommit(ref.getObjectId())))
                // .publishOn(processScheduler)
                .map(RevCommit::getTree);
    }

    @Override
    public Mono<ObjectId> getCurrentVersion() {
        return findMasterRef().map(Ref::getObjectId);
    }

    private Mono<Ref> findMasterRef() {
        return cachedMasterRef.updateAndGet(refMono -> Objects.requireNonNullElseGet(refMono,
                () -> repository.map(Repository::getRefDatabase)
                        .flatMap(db -> asyncService.asyncMono(() -> db.findRef(MASTER_REF)))
                        .cache(REPOSITORY_CACHE_TIME)))
        // .publishOn(processScheduler)
        ;
    }

    @Override
    public void forgetCachedState() {
        cachedMasterRef.set(null);
        cachedMasterTree.set(null);
    }

    @Override
    public Flux<Instant> readAutoadd() {
        CharsetDecoder decoder = StandardCharsets.UTF_8.newDecoder();
        return readObject(".autoadd").map(ObjectLoader::getBytes).map(ByteBuffer::wrap).map(b1 -> {
            try {
                return decoder.decode(b1);
            } catch (CharacterCodingException e) {
                throw new RuntimeException("Cannot read date string", e);
            }
        }).map(CharBuffer::toString).flatMapIterable(s -> Arrays.asList(s.split("\n"))).map(String::trim)
                .filter(l -> !l.isEmpty()).flatMapIterable(l -> {
                    final Optional<Instant> parsed = parseAutoaddLine(l);
                    if (parsed.isEmpty())
                        log.warn("Ignore unreadable line in .autoadd");
                    return parsed.stream().collect(Collectors.toList());
                });
    }

    /** Date only (noon UTC), local date time (UTC) or date time with offset. */
    static Optional<Instant> parseAutoaddLine(final String line) {
        try {
            if (line.length() <= 12)
                return Optional.of(LocalDate.from(DateTimeFormatter.ISO_LOCAL_DATE.parse(line)).atTime(LocalTime.NOON)
                        .atZone(ZoneId.of("UTC")).toInstant());
            try {
                return Optional.of(Instant.from(DateTimeFormatter.ISO_OFFSET_DATE_TIME.parse(line)));
            } catch (DateTimeParseException e) {
                return Optional.of(LocalDateTime.from(DateTimeFormatter.ISO_LOCAL_DATE_TIME.parse(line))
                        .atZone(ZoneId.of("UTC")).toInstant());
            }
        } catch (DateTimeException e) {
            return Optional.empty();
        }
    }

    @Override
    public Mono<Boolean> updateAutoadd(final Collection<Instant> autoaddTimes, Updater.CommitContext context) {
        final TreeSet<Instant> times = new TreeSet<>(autoaddTimes);

        final String newContent = times.stream().map(i -> i.atZone(ZoneId.systemDefault()))
                .map(DateTimeFormatter.ISO_OFFSET_DATE_TIME::format).collect(Collectors.joining("\n"));
        try {
            final File tempFile = File.createTempFile("tmp", ".autoadd");
            try {
                IOUtils.write(newContent, new FileOutputStream(tempFile), StandardCharsets.UTF_8);
                return createUpdater().flatMap(updater -> updater.importFile(tempFile.toPath(), ".autoadd", true)
                        .flatMap(id -> updater.commit(context))).doFinally(signal -> tempFile.delete());
            } catch (IOException ex) {
                tempFile.delete();
                throw ex;
            }
        } catch (IOException ex) {
            return Mono.error(ex);
        }
    }

    @Override
    public Mono<Updater> createUpdater() {
        // the ref and the tree are cached for a while, but another pod may have committed since: an update starts from
        // what is in the repository now (with a stale ref the commit fails with "Lock Failure")
        return Mono.defer(() -> {
            forgetCachedState();
            return createUpdaterOnCurrentState();
        });
    }

    private Mono<Updater> createUpdaterOnCurrentState() {
        return repository.flatMap(
                rep -> findMasterRef().flatMap(r -> readTree(r).map(t -> Tuples.of(Optional.of(r), Optional.of(t))))
                        .defaultIfEmpty(Tuples.of(Optional.empty(), Optional.empty()))
                        .flatMap(t -> asyncService.asyncMono(() -> createUpdater(rep, t.getT1(), t.getT2()))));
    }

    private Updater createUpdater(final Repository rep, final Optional<Ref> masterRef, final Optional<RevTree> tree) {
        Map<ObjectId, String> alreadyExistingFiles = Collections.synchronizedMap(new HashMap<>());
        final DirCache dirCache;
        final DirCacheBuilder builder;
        final boolean isBareRepository = rep.isBare();
        final Function<ObjectReader, Optional<TreeWalk>> treeWalkSupplier;
        final Function<TreeWalk, DirCacheEntry> dirCacheEntryCreator;
        Set<String> replacedFiles = Collections.synchronizedSet(new HashSet<>());
        try {
            if (isBareRepository) {
                dirCache = DirCache.newInCore();

                builder = dirCache.builder();
                treeWalkSupplier = tree.<Function<ObjectReader, Optional<TreeWalk>>> map(revTree -> (reader) -> {
                    try {
                        TreeWalk tw = new TreeWalk(rep, reader);

                        tw.reset(revTree);
                        tw.setRecursive(true);
                        return Optional.of(tw);
                    } catch (IOException e) {
                        throw new RuntimeException("Cannot create tree-walk", e);
                    }
                }).orElseGet(() -> reader -> Optional.empty());

                dirCacheEntryCreator = tw -> {
                    final DirCacheEntry dirCacheEntry = new DirCacheEntry(tw.getPathString());
                    dirCacheEntry.setObjectId(tw.getObjectId(0));
                    dirCacheEntry.setFileMode(tw.getFileMode());
                    return dirCacheEntry;
                };

            } else {
                dirCache = rep.lockDirCache();

                builder = dirCache.builder();
                treeWalkSupplier = reader -> {
                    TreeWalk tw = new TreeWalk(rep, reader);

                    tw.addTree(new DirCacheBuildIterator(builder));
                    tw.setRecursive(true);
                    return Optional.of(tw);
                };
                dirCacheEntryCreator = tw -> tw.getTree(0, DirCacheIterator.class).getDirCacheEntry();
            }
            try (ObjectReader reader = rep.newObjectReader()) {
                final Optional<TreeWalk> optionalTreeWalk = treeWalkSupplier.apply(reader);
                if (optionalTreeWalk.isPresent()) {
                    TreeWalk tw = optionalTreeWalk.get();
                    while (tw.next()) {
                        alreadyExistingFiles.put(tw.getObjectId(0), tw.getPathString());
                    }
                }
            }
        } catch (IOException e) {
            throw new RuntimeException("Cannot prepare updater", e);
        }
        return new Updater() {
            private final List<String> modifiedFiles = Collections.synchronizedList(new ArrayList<>());
            private boolean modified = false;

            @Override
            public Mono<Void> close() {
                if (!isBareRepository)
                    return asyncService.asyncMono(() -> {
                        dirCache.unlock();
                        return "";
                    }).then();
                return Mono.empty();
            }

            @Override
            public Mono<ObjectId> importFile(final Path file, final String name) {
                return importFile(file, name, false);
            }

            @Override
            public Mono<ObjectId> importFile(final Path file, final String name, boolean replaceIfExists) {
                return asyncService.asyncMonoOptional(() -> {
                    try (final ObjectInserter objectInserter = rep.newObjectInserter()) {
                        final ObjectId newFileId = objectInserter.insert(Constants.OBJ_BLOB, Files.size(file),
                                Files.newInputStream(file));
                        synchronized (alreadyExistingFiles) {
                            final String existingFileName = alreadyExistingFiles.get(newFileId);
                            if (existingFileName != null && existingFileName.equals(name)) {
                                log.info("File " + file + " already imported as " + existingFileName + " -> skipping");
                                return Optional.of(newFileId);
                            }
                            alreadyExistingFiles.put(newFileId, name);
                            // only when a new entry is added, otherwise the entry in the tree would be dropped
                            // without replacement (identical file imported again)
                            if (replaceIfExists)
                                replacedFiles.add(name);
                            final DirCacheEntry newEntry = new DirCacheEntry(name);
                            newEntry.setFileMode(FileMode.REGULAR_FILE);
                            newEntry.setObjectId(newFileId);
                            builder.add(newEntry);
                            modified = true;
                            modifiedFiles.add(name);
                        }
                        return Optional.of(newFileId);
                    }
                });
            }

            @Override
            public Mono<Boolean> removeFile(final String name) {
                replacedFiles.add(name);
                synchronized (alreadyExistingFiles) {
                    final boolean wasExisting = alreadyExistingFiles.containsValue(name);
                    modified = true;
                    return Mono.just(wasExisting);
                }
            }

            @Override
            public Mono<Boolean> commit(CommitContext context) {
                final Mono<String> nameMono = getName();
                return Mono.zip(findMasterRef().map(Optional::of).defaultIfEmpty(Optional.empty()), nameMono)
                        .flatMap(t -> executeCommit(context, t.getT1())
                // .log("Commit " + t.getT2())
                ).defaultIfEmpty(Boolean.FALSE).doFinally(signal -> {
                    if (!isBareRepository)
                        dirCache.unlock();
                });
            }

            private Mono<Boolean> executeCommit(final CommitContext context, final Optional<Ref> currentMasterRef) {
                if (!modified) {
                    return Mono.just(true);
                }
                return asyncService.asyncMono(() -> {
                    try {

                        try (ObjectReader reader = rep.newObjectReader()) {
                            final Optional<TreeWalk> apply = treeWalkSupplier.apply(reader);
                            if (apply.isPresent()) {
                                TreeWalk tw = apply.get();
                                while (tw.next()) {
                                    if (!replacedFiles.contains(tw.getPathString()))
                                        builder.add(dirCacheEntryCreator.apply(tw));
                                }
                            }
                        }
                        builder.finish();
                        if (!isBareRepository) {
                            // update index
                            dirCache.write();
                            if (!dirCache.commit()) {
                                return (false);
                            }
                        }
                    } catch (IOException e) {
                        log.warn("Cannot prepare commit", e);
                        return false;
                    }
                    try (final ObjectInserter objectInserter = rep.newObjectInserter()) {

                        final ObjectId treeId = dirCache.writeTree(objectInserter);
                        final CommitBuilder commit = new CommitBuilder();
                        final String username = context.getUsername();
                        final String email = context.getEmail();
                        final PersonIdent author = new PersonIdent(username == null ? "raoa-importer" : username,
                                email == null ? "photos@teamkoenig.ch" : email);
                        if (context.getMessage() != null)
                            commit.setMessage(context.getMessage());
                        commit.setAuthor(author);
                        commit.setCommitter(author);
                        currentMasterRef.map(Ref::getObjectId).ifPresent(commit::setParentIds);
                        commit.setTreeId(treeId);
                        final ObjectId commitId = objectInserter.insert(commit);

                        objectInserter.flush();

                        RevCommit revCommit = rep.parseCommit(commitId);
                        // the branch that is read is "master", so it is the one to update: HEAD may point to another
                        // branch
                        // ("nomaster", a trick of the old sync scripts), then an update of HEAD writes to that branch
                        // and
                        // the check of the old id against master fails for good
                        RefUpdate ru = rep.updateRef(MASTER_REF);
                        ru.setNewObjectId(commitId);
                        ru.setRefLogMessage("auto import" + revCommit.getShortMessage(), false);
                        masterRef.map(Ref::getObjectId).ifPresent(ru::setExpectedOldObjectId);
                        final RefUpdate.Result updateResult = ru.update();
                        switch (updateResult) {
                            case LOCK_FAILURE:
                                throw new IllegalStateException("Lock Failure committing "
                                        + String.join(", ", modifiedFiles) + describeRefState(rep, ru));
                            case NOT_ATTEMPTED:
                            case REJECTED_OTHER_REASON:
                            case REJECTED_MISSING_OBJECT:
                            case IO_FAILURE:
                            case REJECTED_CURRENT_BRANCH:
                            case REJECTED:
                                log.warn("Error committing " + context.getMessage() + " for " + context.getUsername()
                                        + " on " + relativePath + " updateing " + String.join(", ", modifiedFiles)
                                        + ": " + updateResult);
                                return false;

                            case NO_CHANGE:
                            case FAST_FORWARD:
                            case FORCED:
                            case NEW:
                            case RENAMED:
                                if (!isBareRepository)
                                    // checkout index
                                    try (ObjectReader reader = rep.newObjectReader()) {
                                        final File workTree = rep.getWorkTree();
                                        for (int i = 0; i < dirCache.getEntryCount(); i++) {
                                            final DirCacheEntry dirCacheEntry = dirCache.getEntry(i);
                                            if (dirCacheEntry == null)
                                                continue;
                                            final File file = new File(workTree, dirCacheEntry.getPathString());
                                            if (replacedFiles.contains(dirCacheEntry.getPathString()))
                                                file.delete();
                                            if (file.exists())
                                                continue;
                                            @Cleanup
                                            final FileOutputStream outputStream = new FileOutputStream(file);
                                            reader.open(dirCacheEntry.getObjectId()).copyTo(outputStream);
                                        }
                                    }
                                // log.info("Commit successful " + rep.getDirectory());
                                cachedMasterRef.set(null);
                                cachedMasterTree.set(null);
                                return true;
                        }
                    } catch (IOException e) {
                        log.warn("Cannot finish commit", e);
                    }
                    log.warn("Commit not executed");
                    return false;
                });
            }
        };
    }

    @Override
    public Mono<String> getName() {
        return metaIfExists.map(AlbumMeta::getAlbumTitle).defaultIfEmpty(relativePath.getFileName().toString());
    }

    @Override
    public Mono<String> getFullPath() {
        final String pathString = relativePath.toString();
        return repository.map(r -> {
            if (r.isBare() && pathString.endsWith(".git"))
                return pathString.substring(0, pathString.length() - 4);
            else
                return pathString;
        });
    }

    public String toString() {
        return "BareGitAccess[" + relativePath.getFileName().toString() + "]";
    }

    private Mono<String> createName() {
        return repository.map(rep -> {
            if (rep.isBare()) {
                final String filename = rep.getDirectory().getName();
                return filename.substring(0, filename.length() - 4);
            } else {
                return rep.getWorkTree().getName();
            }
        });
    }

    /**
     * What helps to tell a stale lock file from a ref that moved: the id that the update expected, the id the ref has
     * on disk now and the lock files of the repository with their age.
     */
    private static String describeRefState(final Repository rep, final RefUpdate update) {
        final StringBuilder text = new StringBuilder(" (expected old id ").append(update.getExpectedOldObjectId());
        try {
            final Ref current = rep.getRefDatabase().exactRef(MASTER_REF);
            text.append(", master on disk ").append(current == null ? "missing" : current.getObjectId().name());
        } catch (IOException e) {
            text.append(", master unreadable: ").append(e.getMessage());
        }
        for (final String lock : List.of("refs/heads/master.lock", "HEAD.lock", "packed-refs.lock", "index.lock")) {
            final File file = new File(rep.getDirectory(), lock);
            if (file.exists())
                text.append(", ").append(lock).append(" exists, ")
                        .append((System.currentTimeMillis() - file.lastModified()) / 1000).append(" s old");
        }
        return text.append(")").toString();
    }

    private static boolean isLockFailure(final Throwable e) {
        return e instanceof IllegalStateException && e.getMessage() != null
                && e.getMessage().startsWith("Lock Failure");
    }

    @Override
    public Mono<AlbumMeta> getMetadata() {
        return albumMetaSupplier;
    }

    @Override
    public Mono<Boolean> updateMetadata(final Function<AlbumMeta, AlbumMeta> mutation,
            final Updater.CommitContext context) {
        // a commit of someone else between reading and writing is a lock failure: read again and apply the change again
        return Mono.defer(() -> {
            forgetCachedState();
            return freshMetaSupplier.map(mutation)
                    .flatMap((AlbumMeta newMetadata) -> writeNewMetadata(newMetadata, context)).map(u -> true)
                    .defaultIfEmpty(false);
        }).retryWhen(Retry.backoff(3, Duration.ofMillis(250)).filter(BareGitAccess::isLockFailure)
                .onRetryExhaustedThrow((spec, signal) -> signal.failure()));
    }

    @Override
    public Mono<Metadata> entryMetdata(final AnyObjectId entryId) {
        return getMetadata().flatMap(albumMeta -> readObject(entryId).flatMap(
                loader -> asyncService.asyncMono(() -> meterRegistry.timer("git-access.metadata.load").record(() -> {
                    try (final ObjectStream stream = loader.openStream()) {
                        AutoDetectParser parser = new AutoDetectParser();
                        BodyContentHandler handler = new BodyContentHandler();
                        Metadata metadata = new Metadata();
                        @Cleanup
                        final TikaInputStream inputStream = TikaInputStream.get(stream);
                        parser.parse(inputStream, handler, metadata);
                        return metadata;
                    } catch (IOException | SAXException | TikaException e) {
                        throw new RuntimeException("Cannot read metadata of " + entryId, e);
                    }
                }))).cache());
    }

    @Override
    public Mono<XMPMeta> readXmpMeta(final ObjectLoader loader) {
        return asyncService.asyncMono(() -> {
            try (final ObjectStream stream = loader.openStream()) {
                return (XMPMetaFactory.parse(stream));
            }
        });
    }

    @Override
    public Mono<Boolean> writeXmpMeta(final String filename, final XMPMeta xmpMeta,
            final Updater.CommitContext context) {
        return createUpdater().flatMap(updater -> writeXmpMeta(filename, xmpMeta, updater)
                .flatMap(fileId -> updater.commit(context)).filter(ok -> ok));
    }

    @Override
    public Mono<ObjectId> writeXmpMeta(final String filename, final XMPMeta xmpMeta, final Updater updater) {
        return asyncService.asyncMono(() -> {
            final File file = File.createTempFile("data", ".xmp");
            try {
                final OutputStream fos = new FileOutputStream(file);
                XMPMetaFactory.serialize(xmpMeta, fos);
                fos.close();
                return updater.importFile(file.toPath(), filename, true).doFinally(signal -> file.delete());
            } catch (IOException ex) {
                file.delete();
                throw ex;
            }
        }).flatMap(Function.identity());
    }

    @Override
    public Mono<Repository> getRepository() {
        return repository;
    }
}
