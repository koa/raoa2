package ch.bergturbenthal.raoa.libs.service.impl;

import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.attribute.FileTime;
import java.time.Duration;
import java.time.Instant;
import java.util.List;
import java.util.concurrent.atomic.AtomicReference;
import java.util.stream.Stream;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;

class TransferLeaseTest {
    @TempDir
    Path repository;

    private final AtomicReference<Instant> now = new AtomicReference<>(Instant.parse("2026-12-23T10:00:00Z"));
    private TransferLease lease;

    @BeforeEach
    void setUp() {
        lease = new TransferLease(now::get, false);
    }

    private List<String> leases() throws IOException {
        try (Stream<Path> files = Files.list(repository)) {
            return files.map(f -> f.getFileName().toString()).filter(n -> n.startsWith(TransferLease.LEASE_PREFIX))
                    .toList();
        }
    }

    private void lock(final Instant touched) throws IOException {
        final Path lock = repository.resolve(TransferLease.REPACK_LOCK);
        Files.writeString(lock, "");
        Files.setLastModifiedTime(lock, FileTime.from(touched));
    }

    @Test
    void aRepositoryThatWasMovedAwayIsForgottenQuietly() throws Exception {
        final Path moved = Files.createDirectory(repository.resolve("album.git-partial"));
        final TransferLease.Handle handle = lease.acquire(moved);
        handle.close();
        Files.move(moved, repository.resolve("album.git"));
        lease.refresh();
        // nothing is created at the old place and the entry is gone: the next refresh has nothing to do
        assertEquals(false, Files.exists(moved));
        lease.refresh();
        assertEquals(false, Files.exists(moved));
    }

    @Test
    void forgetRemovesTheLeaseFile() throws Exception {
        lease.acquire(repository).close();
        assertEquals(1, leases().size());
        lease.forget(repository);
        assertEquals(0, leases().size());
        lease.refresh();
        assertEquals(0, leases().size());
    }

    @Test
    void writesALeaseWhileATransferRuns() throws Exception {
        final TransferLease.Handle handle = lease.acquire(repository);
        assertEquals(1, leases().size());
        handle.close();
        // the lease stays a while: a fetch is more than one request
        lease.refresh();
        assertEquals(1, leases().size());
        now.set(now.get().plus(TransferLease.GRACE).plusSeconds(1));
        lease.refresh();
        assertEquals(0, leases().size());
    }

    @Test
    void keepsTheLeaseTouchedWhileATransferRuns() throws Exception {
        final TransferLease.Handle handle = lease.acquire(repository);
        final Path file = repository.resolve(leases().get(0));
        now.set(now.get().plus(Duration.ofMinutes(10)));
        lease.refresh();
        assertEquals(now.get(), Files.getLastModifiedTime(file).toInstant());
        handle.close();
    }

    @Test
    void twoTransfersShareOneLease() throws Exception {
        final TransferLease.Handle first = lease.acquire(repository);
        final TransferLease.Handle second = lease.acquire(repository);
        assertEquals(1, leases().size());
        first.close();
        now.set(now.get().plus(TransferLease.GRACE).plusSeconds(1));
        lease.refresh();
        assertEquals(1, leases().size(), "the second transfer still runs");
        second.close();
        now.set(now.get().plus(TransferLease.GRACE).plusSeconds(1));
        lease.refresh();
        assertEquals(0, leases().size());
    }

    @Test
    void closingTwiceCountsOnce() throws Exception {
        final TransferLease.Handle first = lease.acquire(repository);
        final TransferLease.Handle second = lease.acquire(repository);
        first.close();
        first.close();
        now.set(now.get().plus(TransferLease.GRACE).plusSeconds(1));
        lease.refresh();
        assertEquals(1, leases().size(), "closing the first twice must not end the second");
        second.close();
    }

    @Test
    void givesWayToARunningRepack() throws Exception {
        lock(now.get().minusSeconds(60));
        assertThrows(TransferLease.RepackRunningException.class, () -> lease.acquire(repository));
        now.set(now.get().plus(TransferLease.GRACE).plusSeconds(1));
        lease.refresh();
        assertEquals(0, leases().size(), "a refused transfer leaves no lease behind");
    }

    @Test
    void ignoresALockOfARepackThatIsGone() throws Exception {
        lock(now.get().minus(TransferLease.STALE).minusSeconds(1));
        lease.acquire(repository).close();
    }

    @Test
    void closingTheServiceRemovesTheLeases() throws Exception {
        lease.acquire(repository);
        lease.close();
        assertEquals(0, leases().size());
    }
}
