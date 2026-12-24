package ch.bergturbenthal.raoa.coordinator.service.impl.sync;

import ch.bergturbenthal.raoa.coordinator.model.CoordinatorProperties;
import ch.bergturbenthal.raoa.elastic.model.AlbumData;
import ch.bergturbenthal.raoa.elastic.model.Peer;
import ch.bergturbenthal.raoa.elastic.repository.AlbumDataRepository;
import ch.bergturbenthal.raoa.elastic.service.PeerService;
import ch.bergturbenthal.raoa.elastic.service.impl.PeerCipher;
import ch.bergturbenthal.raoa.libs.service.AlbumList;
import ch.bergturbenthal.raoa.libs.sync.AlbumHead;
import ch.bergturbenthal.raoa.libs.sync.AlbumSynchronizer;
import io.micrometer.core.instrument.Counter;
import io.micrometer.core.instrument.MeterRegistry;
import java.time.Duration;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Optional;
import java.util.Set;
import java.util.UUID;
import java.util.stream.Collectors;
import lombok.extern.slf4j.Slf4j;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.scheduling.annotation.Scheduled;
import org.springframework.stereotype.Service;

/**
 * Tells the paired instances when an album of this instance has a new state ("album X has a new state"), so that they
 * fetch it at once instead of at the end of their round. It looks at the commit of every album and whether the index
 * knows it: a new commit (import, push, metadata) of an album in the index is news, and so is an album that has just
 * come into the index (the poller has read it: only from then on is it offered, see {@code PeerController}); an album
 * that is not in the index yet is no news, the other instance would not get it. {@code .meta} is no album of the index
 * and is always offered. The commits that this instance fetched from the instance it tells are no news either. A notice
 * that does not arrive costs nothing: the round of the other instance fetches it later.
 */
@Slf4j
@Service
public class PeerChangeNotifier {
    private final PeerService peerService;
    private final PeerCipher cipher;
    private final PeerAlbumsClient client;
    private final AlbumList albumList;
    private final PeerSyncService syncService;
    private final CoordinatorProperties.Sync settings;
    private final MeterRegistry meterRegistry;
    private final IndexedAlbums indexed;
    /**
     * the commit of every album that is offered (in the index, or .meta) at the last look; null until the first one
     * (what was there at the start is no news)
     */
    private Map<UUID, String> known;

    /** The ids of the albums that the index knows. */
    @FunctionalInterface
    interface IndexedAlbums {
        Set<UUID> ids();
    }

    @Autowired
    public PeerChangeNotifier(final PeerService peerService, final PeerCipher cipher, final PeerAlbumsClient client,
            final AlbumList albumList, final PeerSyncService syncService,
            final CoordinatorProperties coordinatorProperties, final MeterRegistry meterRegistry,
            final AlbumDataRepository albumDataRepository) {
        this(peerService, cipher, client, albumList, syncService, coordinatorProperties, meterRegistry,
                () -> Optional.ofNullable(albumDataRepository.findAll().map(AlbumData::getRepositoryId)
                        .collect(Collectors.toSet()).block(Duration.ofMinutes(1))).orElse(Set.of()));
    }

    PeerChangeNotifier(final PeerService peerService, final PeerCipher cipher, final PeerAlbumsClient client,
            final AlbumList albumList, final PeerSyncService syncService,
            final CoordinatorProperties coordinatorProperties, final MeterRegistry meterRegistry,
            final IndexedAlbums indexed) {
        this.indexed = indexed;
        this.peerService = peerService;
        this.cipher = cipher;
        this.client = client;
        this.albumList = albumList;
        this.syncService = syncService;
        this.settings = coordinatorProperties.getSync();
        this.meterRegistry = meterRegistry;
    }

    @Scheduled(initialDelayString = "PT1M", fixedDelayString = "${raoa.coordinator.sync.notify-check:PT30S}")
    public void check() {
        if (!settings.isEnabled())
            return;
        try {
            notifyPeers();
        } catch (RuntimeException e) {
            log.warn("Cannot tell the paired instances about new albums", e);
        }
    }

    /** One look; the result is how many albums were news. */
    int notifyPeers() {
        final List<Peer> peers = peerService.listPeers().filter(peer -> !peer.isPaused()).collectList()
                .block(Duration.ofMinutes(1));
        if (peers == null || peers.isEmpty() || !cipher.isConfigured()) {
            known = null;
            return 0;
        }
        final List<AlbumHead> heads = AlbumHead.Reader.read(albumList).collectList().block(Duration.ofMinutes(5));
        if (heads == null)
            return 0;
        final Set<UUID> inIndex = indexed.ids();
        final Map<UUID, String> seen = new HashMap<>();
        for (final AlbumHead head : heads)
            if (AlbumSynchronizer.META_PATH.equals(head.path()) || inIndex.contains(head.id()))
                seen.put(head.id(), head.head());
        final Map<UUID, String> before = known;
        known = seen;
        if (before == null)
            return 0;
        final List<AlbumHead> news = heads.stream().filter(head -> head.head() != null && seen.containsKey(head.id()))
                .filter(head -> !Objects.equals(before.get(head.id()), head.head())).toList();
        if (news.isEmpty())
            return 0;
        for (final Peer peer : peers) {
            final List<UUID> albums = news.stream()
                    .filter(head -> !syncService.hasFetched(peer.getId(), head.id(), head.head())).map(AlbumHead::id)
                    .toList();
            if (!albums.isEmpty())
                tell(peer, albums);
        }
        return news.size();
    }

    private void tell(final Peer peer, final List<UUID> albums) {
        String result = "sent";
        try {
            client.notifyChange(peer.getBaseUrl(), peer.getRemoteId(), cipher.decrypt(peer.getOutboundToken()), albums);
            log.info("Told {} about {} albums with a new state", peer.getName(), albums.size());
        } catch (PeerAlbumsClient.ProblemException e) {
            result = "failed";
            log.info("Cannot tell {} about new albums: {} ({})", peer.getName(), e.getProblem(), e.getMessage());
        } catch (RuntimeException e) {
            result = "failed";
            log.info("Cannot tell {} about new albums", peer.getName(), e);
        }
        Counter.builder("raoa.sync.notifications").description("Notices of new albums to paired instances")
                .tag("peer", peer.getName()).tag("result", result).register(meterRegistry).increment();
    }
}
