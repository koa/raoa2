package ch.bergturbenthal.raoa.elastic.service.impl;

import ch.bergturbenthal.raoa.elastic.PeerProperties;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.MessageDigest;
import java.security.SecureRandom;
import java.util.Base64;
import javax.crypto.Cipher;
import javax.crypto.spec.GCMParameterSpec;
import javax.crypto.spec.SecretKeySpec;
import lombok.extern.slf4j.Slf4j;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.stereotype.Component;

/**
 * Encrypts the token with which this instance logs in to a paired instance (AES-256-GCM), so that it does not stand in
 * clear text in the index. The key comes from <code>raoa.peer.secret</code>. Lost or changed, the stored tokens cannot
 * be read any more and the instances have to be paired again.
 */
@Slf4j
@Component
public class PeerCipher {
    private static final String PREFIX = "v1:";
    private static final String LABEL = "raoa peer token key";
    private static final int IV_LENGTH = 12;
    private static final SecureRandom RANDOM = new SecureRandom();
    private final SecretKeySpec key;

    @Autowired
    public PeerCipher(final PeerProperties properties) {
        this(properties.getSecret());
    }

    public PeerCipher(final String secret) {
        if (secret == null || secret.isBlank()) {
            key = null;
            log.info("No raoa.peer.secret configured: instances cannot be paired");
        } else {
            try {
                final MessageDigest digest = MessageDigest.getInstance("SHA-256");
                digest.update(LABEL.getBytes(StandardCharsets.UTF_8));
                key = new SecretKeySpec(digest.digest(secret.getBytes(StandardCharsets.UTF_8)), "AES");
            } catch (GeneralSecurityException e) {
                throw new IllegalStateException(e);
            }
        }
    }

    public boolean isConfigured() {
        return key != null;
    }

    private SecretKeySpec requireKey() {
        if (key == null)
            throw new IllegalStateException("raoa.peer.secret is not configured");
        return key;
    }

    public String encrypt(final String text) {
        try {
            final byte[] iv = new byte[IV_LENGTH];
            RANDOM.nextBytes(iv);
            final Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.ENCRYPT_MODE, requireKey(), new GCMParameterSpec(128, iv));
            final byte[] encrypted = cipher.doFinal(text.getBytes(StandardCharsets.UTF_8));
            final byte[] all = new byte[iv.length + encrypted.length];
            System.arraycopy(iv, 0, all, 0, iv.length);
            System.arraycopy(encrypted, 0, all, iv.length, encrypted.length);
            return PREFIX + Base64.getEncoder().encodeToString(all);
        } catch (GeneralSecurityException e) {
            throw new IllegalStateException(e);
        }
    }

    /**
     * @throws IllegalStateException
     *             the text was not made with this key (or is damaged)
     */
    public String decrypt(final String stored) {
        if (stored == null || !stored.startsWith(PREFIX))
            throw new IllegalStateException("Unknown format of the encrypted token");
        try {
            final byte[] all = Base64.getDecoder().decode(stored.substring(PREFIX.length()));
            final Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.DECRYPT_MODE, requireKey(), new GCMParameterSpec(128, all, 0, IV_LENGTH));
            return new String(cipher.doFinal(all, IV_LENGTH, all.length - IV_LENGTH), StandardCharsets.UTF_8);
        } catch (GeneralSecurityException | IllegalArgumentException e) {
            throw new IllegalStateException("The token cannot be decrypted (changed raoa.peer.secret?)", e);
        }
    }
}
