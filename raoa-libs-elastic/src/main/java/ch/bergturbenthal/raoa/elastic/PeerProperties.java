package ch.bergturbenthal.raoa.elastic;

import lombok.Data;
import org.springframework.boot.context.properties.ConfigurationProperties;

/** The settings of the pairing with other instances (see {@link ch.bergturbenthal.raoa.elastic.model.Peer}). */
@ConfigurationProperties(prefix = "raoa.peer")
@Data
public class PeerProperties {
    /**
     * Key for the tokens of the paired instances in the index (see PeerCipher), <code>raoa.peer.secret</code>. Viewer
     * and coordinator have to use the same one. Without it no instance can be paired; if it is lost or changed, the
     * instances have to be paired again.
     */
    private String secret;
}
