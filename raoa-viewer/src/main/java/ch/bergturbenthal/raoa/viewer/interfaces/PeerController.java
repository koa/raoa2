package ch.bergturbenthal.raoa.viewer.interfaces;

import ch.bergturbenthal.raoa.elastic.model.AlbumData;
import ch.bergturbenthal.raoa.elastic.model.User;
import ch.bergturbenthal.raoa.elastic.repository.AlbumDataRepository;
import ch.bergturbenthal.raoa.libs.service.AlbumList;
import ch.bergturbenthal.raoa.elastic.service.PeerService;
import ch.bergturbenthal.raoa.libs.sync.AlbumHead;
import ch.bergturbenthal.raoa.libs.sync.AlbumSynchronizer;
import ch.bergturbenthal.raoa.libs.sync.ChangeNotice;
import ch.bergturbenthal.raoa.viewer.service.AuthorizationManager;
import ch.bergturbenthal.raoa.viewer.service.peer.PairingException;
import ch.bergturbenthal.raoa.viewer.service.peer.PairingService;
import ch.bergturbenthal.raoa.viewer.service.peer.PeerTransport;
import java.time.Duration;
import java.time.Instant;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import lombok.extern.slf4j.Slf4j;
import org.springframework.http.HttpStatus;
import org.springframework.http.ResponseEntity;
import org.springframework.security.core.context.SecurityContextHolder;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.RequestBody;
import org.springframework.web.bind.annotation.RestController;
import reactor.core.publisher.Flux;

/** What another instance calls: it hands in a pairing code, and it asks how this instance is doing. */
@Slf4j
@RestController
public class PeerController {
    private final PairingService pairingService;
    private final AuthorizationManager authorizationManager;
    private final AlbumList albumList;
    private final PeerService peerService;
    private final AlbumDataRepository albumDataRepository;

    public PeerController(final PairingService pairingService, final AuthorizationManager authorizationManager,
            final AlbumList albumList, final PeerService peerService, final AlbumDataRepository albumDataRepository) {
        this.peerService = peerService;
        this.albumDataRepository = albumDataRepository;
        this.pairingService = pairingService;
        this.authorizationManager = authorizationManager;
        this.albumList = albumList;
    }

    /**
     * Without a login: the secret of the code is the proof. Every refusal is a 403 and says nothing about why (a wrong
     * secret and an expired one look the same).
     */
    @PostMapping("/rest/pairing/redeem")
    public ResponseEntity<PeerTransport.RedeemResponse> redeem(@RequestBody final PeerTransport.RedeemRequest request) {
        try {
            final PeerTransport.RedeemResponse response = pairingService.redeem(request).block(Duration.ofSeconds(15));
            return response == null ? ResponseEntity.status(HttpStatus.FORBIDDEN).build() : ResponseEntity.ok(response);
        } catch (PairingException e) {
            log.info("A pairing code was refused: {} ({})", e.getFailure(), e.getMessage());
            return ResponseEntity
                    .status(e.getFailure() == PairingException.Failure.NOT_CONFIGURED ? HttpStatus.NOT_IMPLEMENTED
                            : HttpStatus.FORBIDDEN)
                    .build();
        }
    }

    /** Only for a paired instance (the login of a pairing), nobody else. */
    @GetMapping("/rest/peer/status")
    public ResponseEntity<PeerTransport.Status> status() {
        final User user = authorizationManager.currentUser(SecurityContextHolder.getContext())
                .block(Duration.ofSeconds(10));
        if (user == null)
            return ResponseEntity.status(HttpStatus.UNAUTHORIZED).build();
        if (!user.isReadAll())
            return ResponseEntity.status(HttpStatus.FORBIDDEN).build();
        final Long albums = authorizationManager.findVisibleAlbumsOfUser(user).count().block(Duration.ofSeconds(30));
        return ResponseEntity.ok(new PeerTransport.Status(albums == null ? 0 : albums.intValue()));
    }

    /**
     * Every album with its path, id and the commit of {@code master}, in one answer: the other instance decides from it
     * what to fetch (the sync script asked for every album on its own). Only for a paired instance, which reads every
     * album.
     */
    @GetMapping("/rest/peer/albums")
    public ResponseEntity<List<AlbumHead>> albums() {
        final User user = authorizationManager.currentUser(SecurityContextHolder.getContext())
                .block(Duration.ofSeconds(10));
        if (user == null)
            return ResponseEntity.status(HttpStatus.UNAUTHORIZED).build();
        if (!user.isReadAll())
            return ResponseEntity.status(HttpStatus.FORBIDDEN).build();
        final List<AlbumHead> heads = AlbumHead.Reader.read(albumList).collectList().block(Duration.ofMinutes(2));
        return ResponseEntity.ok(withAlbumTimes(heads, albumDataRepository.findAll()));
    }

    /**
     * Only the albums that are in the index are offered, each with the timestamp by which it is sorted
     * ({@code AlbumData.createTime}): the other instance selects the albums to fetch by it, not by the time of the last
     * commit, which any later change moves. An album that the index does not know (the poller has not read it yet) is
     * not synchronized, and neither is anything while the index cannot be read (the error goes to the caller). The
     * metadata repository is no album of the index and always belongs to the list. An album without photos is in the
     * index without a time: the last commit counts for it.
     */
    static List<AlbumHead> withAlbumTimes(final List<AlbumHead> heads, final Flux<AlbumData> albums) {
        if (heads == null)
            return List.of();
        final Map<UUID, java.time.Instant> times = new java.util.HashMap<>();
        albums.doOnNext(data -> times.put(data.getRepositoryId(), data.getCreateTime())).then()
                .block(Duration.ofSeconds(30));
        return heads.stream()
                .filter(head -> AlbumSynchronizer.META_PATH.equals(head.path()) || times.containsKey(head.id()))
                .map(head -> head.withAlbumTime(times.get(head.id()))).toList();
    }

    /**
     * A paired instance says that albums have a new state. Only remembered (in Elasticsearch, so that the coordinator
     * finds it whichever pod took the call): the coordinator then fetches from that instance without waiting for its
     * next round. Only for a paired instance.
     */
    @PostMapping("/rest/peer/changed")
    public ResponseEntity<Void> changed(@RequestBody final ChangeNotice notice) {
        final User user = authorizationManager.currentUser(SecurityContextHolder.getContext())
                .block(Duration.ofSeconds(10));
        if (user == null)
            return ResponseEntity.status(HttpStatus.UNAUTHORIZED).build();
        if (!user.isReadAll())
            return ResponseEntity.status(HttpStatus.FORBIDDEN).build();
        peerService.recordChange(user.getId(), Instant.now(), notice.albums().size(), false)
                .block(Duration.ofSeconds(30));
        return ResponseEntity.accepted().build();
    }
}
