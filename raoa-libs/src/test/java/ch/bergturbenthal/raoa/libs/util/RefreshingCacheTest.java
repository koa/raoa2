package ch.bergturbenthal.raoa.libs.util;

import org.junit.jupiter.api.Test;
import reactor.core.publisher.Mono;
import reactor.core.publisher.Sinks;

import java.time.Duration;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicLong;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

class RefreshingCacheTest {
    private static final Duration MAX_AGE = Duration.ofMinutes(5);

    private final AtomicLong now = new AtomicLong();
    private final AtomicInteger loads = new AtomicInteger();

    private void advance(final Duration duration) {
        now.addAndGet(duration.toNanos());
    }

    private RefreshingCache<String> cache() {
        return new RefreshingCache<>("test", () -> Mono.fromSupplier(() -> "value " + loads.incrementAndGet()), MAX_AGE,
                now::get);
    }

    @Test
    void loadsOnceWhileTheValueIsYoung() {
        final RefreshingCache<String> cache = cache();
        assertEquals("value 1", cache.get().block());
        advance(Duration.ofMinutes(4));
        assertEquals("value 1", cache.get().block());
        assertEquals(1, loads.get());
    }

    @Test
    void anOldValueIsAnsweredAtOnceAndReloadedInTheBackground() {
        final Sinks.One<String> reload = Sinks.one();
        final AtomicInteger calls = new AtomicInteger();
        final RefreshingCache<String> cache = new RefreshingCache<>("test",
                () -> calls.incrementAndGet() == 1 ? Mono.just("first") : reload.asMono(), MAX_AGE, now::get);
        assertEquals("first", cache.get().block());
        advance(MAX_AGE.plusSeconds(1));
        assertTrue(cache.isStale());

        // the reload is not finished, but the answer comes at once, with the old value
        assertEquals("first", cache.get().block(Duration.ofSeconds(1)));
        assertEquals("first", cache.get().block(Duration.ofSeconds(1)));
        assertEquals(2, calls.get(), "one reload at a time");

        reload.tryEmitValue("second");
        assertEquals("second", cache.get().block());
        assertFalse(cache.isStale());
    }

    @Test
    void theFirstLoadIsWaitedForAndSharedByAllWaiters() {
        final Sinks.One<String> load = Sinks.one();
        final AtomicInteger calls = new AtomicInteger();
        final RefreshingCache<String> cache = new RefreshingCache<>("test", () -> {
            calls.incrementAndGet();
            return load.asMono();
        }, MAX_AGE, now::get);
        final Mono<String> first = cache.get();
        final Mono<String> second = cache.get();
        assertThrows(IllegalStateException.class, () -> first.block(Duration.ofMillis(50)));
        load.tryEmitValue("done");
        assertEquals("done", first.block());
        assertEquals("done", second.block());
        assertEquals(1, calls.get());
    }

    @Test
    void aWaiterThatGivesUpDoesNotStopTheLoad() {
        final Sinks.One<String> load = Sinks.one();
        final RefreshingCache<String> cache = new RefreshingCache<>("test", load::asMono, MAX_AGE, now::get);
        assertThrows(IllegalStateException.class, () -> cache.get().block(Duration.ofMillis(50)));
        load.tryEmitValue("late");
        assertTrue(cache.hasValue());
        assertEquals("late", cache.get().block(Duration.ofSeconds(1)));
    }

    @Test
    void invalidateForcesAFreshLoadAndDropsALoadThatStartedBefore() {
        final AtomicInteger calls = new AtomicInteger();
        final Sinks.One<String> slow = Sinks.one();
        final RefreshingCache<String> cache = new RefreshingCache<>("test",
                () -> calls.incrementAndGet() == 1 ? slow.asMono() : Mono.just("fresh"), MAX_AGE, now::get);
        cache.refresh();
        cache.invalidate();
        assertFalse(cache.hasValue());
        assertEquals("fresh", cache.get().block());
        slow.tryEmitValue("outdated");
        assertEquals("fresh", cache.get().block(), "a result from before the invalidation is not stored");
    }

    @Test
    void aFailedReloadKeepsTheOldValueAndWaitsBeforeTheNextTry() {
        final AtomicInteger calls = new AtomicInteger();
        final RefreshingCache<String> cache = new RefreshingCache<>("test", () -> {
            final int call = calls.incrementAndGet();
            return call == 2 ? Mono.error(new IllegalStateException("disk")) : Mono.just("value " + call);
        }, MAX_AGE, now::get);
        assertEquals("value 1", cache.get().block());
        advance(MAX_AGE.plusSeconds(1));
        assertEquals("value 1", cache.get().block());
        assertEquals(2, calls.get());
        assertEquals("value 1", cache.get().block());
        assertEquals(2, calls.get(), "no new try during the retry delay");
        advance(RefreshingCache.RETRY_DELAY.plusSeconds(1));
        assertEquals("value 1", cache.get().block());
        assertEquals(3, calls.get());
        assertEquals("value 3", cache.get().block());
    }

    @Test
    void aFailedFirstLoadIsTriedAgainByTheNextRequest() {
        final AtomicInteger calls = new AtomicInteger();
        final RefreshingCache<String> cache = new RefreshingCache<>("test",
                () -> calls.incrementAndGet() == 1 ? Mono.error(new IllegalStateException("disk")) : Mono.just("ok"),
                MAX_AGE, now::get);
        assertThrows(IllegalStateException.class, () -> cache.get().block());
        assertEquals("ok", cache.get().block());
    }

    @Test
    void theAgeIsKnownOnlyWithAValue() {
        final RefreshingCache<String> cache = cache();
        assertNull(cache.age());
        cache.get().block();
        advance(Duration.ofSeconds(30));
        assertEquals(Duration.ofSeconds(30), cache.age());
    }

    @Test
    void refreshTriesAgainAfterAFailedFirstLoadButNotAtOnce() {
        final AtomicInteger calls = new AtomicInteger();
        final RefreshingCache<String> cache = new RefreshingCache<>("test",
                () -> calls.incrementAndGet() == 1 ? Mono.error(new IllegalStateException("disk")) : Mono.just("ok"),
                MAX_AGE, now::get);
        cache.refresh();
        assertFalse(cache.hasValue());
        cache.refresh();
        assertEquals(1, calls.get(), "not again at once");
        advance(RefreshingCache.RETRY_DELAY.plusSeconds(1));
        cache.refresh();
        assertTrue(cache.hasValue());
        assertEquals(2, calls.get());
    }

    @Test
    void worksWithANegativeNanoTime() {
        now.set(-5_000_000_000L);
        final RefreshingCache<String> cache = cache();
        assertEquals("value 1", cache.get().block());
        advance(MAX_AGE.plusSeconds(1));
        cache.get().block();
        assertEquals(2, loads.get());
    }

    @Test
    void hasLoadedOnceStaysTrueAfterAnInvalidation() {
        final RefreshingCache<String> cache = cache();
        assertFalse(cache.hasLoadedOnce());
        cache.get().block();
        cache.invalidate();
        assertFalse(cache.hasValue());
        assertTrue(cache.hasLoadedOnce());
    }
}
