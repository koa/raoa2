package ch.bergturbenthal.raoa.viewer.interfaces;

import ch.bergturbenthal.raoa.elastic.model.User;
import ch.bergturbenthal.raoa.viewer.service.AuthorizationManager;
import ch.bergturbenthal.raoa.viewer.service.peer.PairingException;
import ch.bergturbenthal.raoa.viewer.service.peer.PairingService;
import ch.bergturbenthal.raoa.viewer.service.peer.PeerTransport;
import java.time.Duration;
import lombok.extern.slf4j.Slf4j;
import org.springframework.http.HttpStatus;
import org.springframework.http.ResponseEntity;
import org.springframework.security.core.context.SecurityContextHolder;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.RequestBody;
import org.springframework.web.bind.annotation.RestController;

/** What another instance calls: it hands in a pairing code, and it asks how this instance is doing. */
@Slf4j
@RestController
public class PeerController {
    private final PairingService pairingService;
    private final AuthorizationManager authorizationManager;

    public PeerController(final PairingService pairingService, final AuthorizationManager authorizationManager) {
        this.pairingService = pairingService;
        this.authorizationManager = authorizationManager;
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
}
