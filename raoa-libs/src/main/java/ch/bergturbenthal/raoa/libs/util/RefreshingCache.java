package ch.bergturbenthal.raoa.libs.util;

import lombok.extern.slf4j.Slf4j;
import reactor.core.publisher.Mono;

import java.time.Duration;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.LongSupplier;
import java.util.function.Supplier;

/**
 * Holds one value that is expensive to load. Once there is a value it is always answered at once: when it is older than
 * {@code maxAge}, the first request starts a reload in the background and gets the old value, so nobody waits for the
 * reload. Only the very first load (and the load after {@link #invalidate()}) has to be waited for.
 * <p>
 * At most one load runs at a time, and it runs to its end even if the one who asked gives up (e.g. a blocking read with
 * a timeout). A failed reload keeps the old value and is tried again after {@link #RETRY_DELAY}.
 */
@Slf4j
public class RefreshingCache<T> {
    static final Duration RETRY_DELAY = Duration.ofSeconds(10);

    private final String name;
    private final Supplier<Mono<T>> loader;
    private final Duration maxAge;
    private final LongSupplier nanoTime;

    private T value;
    private boolean loaded;
    /** true as soon as a load has worked once, also after {@link #invalidate()} */
    private boolean everLoaded;
    private long loadedAt;
    /** nanoTime before which a failed load is not tried again in the background, null if the last load worked */
    private Long nextAttemptAt;
    /** counts the invalidations: the result of a load that started before one is not stored */
    private long generation;
    private Mono<T> running;

    public RefreshingCache(final String name, final Supplier<Mono<T>> loader, final Duration maxAge) {
        this(name, loader, maxAge, System::nanoTime);
    }

    RefreshingCache(final String name, final Supplier<Mono<T>> loader, final Duration maxAge,
            final LongSupplier nanoTime) {
        this.name = name;
        this.loader = loader;
        this.maxAge = maxAge;
        this.nanoTime = nanoTime;
    }

    /** The value; an old one at once (a reload runs in the background), waits only if there is none yet. */
    public Mono<T> get() {
        return Mono.defer(() -> {
            final T known;
            final boolean reload;
            synchronized (this) {
                if (!loaded) {
                    return load();
                }
                known = value;
                reload = isOlderThanMaxAge() && retryAllowed();
            }
            if (reload) {
                load();
            }
            return Mono.just(known);
        });
    }

    /** The result of the load that runs now, or of a new one: waits for the loader in every case. */
    public Mono<T> getFresh() {
        return Mono.defer(this::load);
    }

    /**
     * Starts a reload in the background (if none runs and the last one did not just fail) and keeps the old value until
     * it is done.
     */
    public void refresh() {
        synchronized (this) {
            if (!retryAllowed()) {
                return;
            }
        }
        load();
    }

    /** Forgets the value: the next request waits for a new load. */
    public synchronized void invalidate() {
        generation++;
        loaded = false;
        value = null;
        running = null;
    }

    public synchronized boolean hasValue() {
        return loaded;
    }

    /** true as soon as a load has worked once: unlike {@link #hasValue()} it stays true after an invalidation */
    public synchronized boolean hasLoadedOnce() {
        return everLoaded;
    }

    /** true if there is a value that is older than the maximum age (a reload is due or runs) */
    public synchronized boolean isStale() {
        return loaded && isOlderThanMaxAge();
    }

    /** Age of the value, or null if there is none. */
    public synchronized Duration age() {
        return loaded ? Duration.ofNanos(nanoTime.getAsLong() - loadedAt) : null;
    }

    private boolean retryAllowed() {
        return nextAttemptAt == null || nanoTime.getAsLong() - nextAttemptAt >= 0;
    }

    private boolean isOlderThanMaxAge() {
        return nanoTime.getAsLong() - loadedAt >= maxAge.toNanos();
    }

    private Mono<T> load() {
        final Mono<T> started;
        synchronized (this) {
            if (running != null) {
                return running;
            }
            final long startGeneration = generation;
            final AtomicReference<Mono<T>> self = new AtomicReference<>();
            started = Mono.defer(loader).doOnNext(result -> stored(result, startGeneration))
                    .doOnError(error -> failed(startGeneration, error)).doFinally(signal -> finished(self.get()))
                    .cache();
            self.set(started);
            running = started;
        }
        // runs independent of who waits for it
        started.subscribe(result -> {
        }, error -> {
        });
        return started;
    }

    private synchronized void stored(final T result, final long startGeneration) {
        everLoaded = true;
        if (startGeneration == generation) {
            value = result;
            loaded = true;
            loadedAt = nanoTime.getAsLong();
            nextAttemptAt = null;
        }
    }

    private synchronized void failed(final long startGeneration, final Throwable error) {
        log.warn("Cannot load {}{}", name, startGeneration == generation && loaded ? ", keeping the old value" : "",
                error);
        nextAttemptAt = nanoTime.getAsLong() + RETRY_DELAY.toNanos();
    }

    private synchronized void finished(final Mono<T> mono) {
        if (running == mono) {
            running = null;
        }
    }
}
