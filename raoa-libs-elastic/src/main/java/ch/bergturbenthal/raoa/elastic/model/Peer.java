package ch.bergturbenthal.raoa.elastic.model;

import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.security.SecureRandom;
import java.nio.charset.StandardCharsets;
import java.time.Instant;
import java.util.Collections;
import java.util.HexFormat;
import java.util.UUID;
import lombok.Builder;
import lombok.Value;
import org.springframework.data.annotation.Id;
import org.springframework.data.elasticsearch.annotations.Document;
import org.springframework.data.elasticsearch.annotations.Field;
import org.springframework.data.elasticsearch.annotations.FieldType;

/**
 * Another instance that this instance is paired with (the mobile and the central instance synchronize their
 * repositories). Every instance keeps its own document per pairing: it is not part of the {@code .meta} repository,
 * which is synchronized itself.
 * <p>
 * A pairing holds two accesses, one for each direction. The one of the other instance into this one is checked by
 * {@link #acceptsToken(String)}: the other instance logs in with {@link #id} as the user name and the token as the
 * password. The one into the other instance ({@link #remoteId}, {@link #outboundToken}) is used by this instance.
 */
@Document(indexName = "peer_1", createIndex = true)
@Value
@Builder(toBuilder = true)
public class Peer {
    private static final SecureRandom RANDOM = new SecureRandom();
    private static final String TOKEN_CHARS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

    @Id
    @Field(type = FieldType.Keyword)
    UUID id;

    /** the name that the other instance gave itself, only for the display */
    @Field(type = FieldType.Keyword)
    String name;

    /** the address of the other instance: <code>https://host</code> (a port or http only for tests) */
    @Field(type = FieldType.Keyword)
    String baseUrl;

    /** SHA-256 of the token with which the other instance logs in to this one */
    @Field(type = FieldType.Keyword)
    String inboundTokenHash;

    /** the id with which this instance logs in to the other one (its {@link #id} of this pairing) */
    @Field(type = FieldType.Keyword)
    UUID remoteId;

    /** the token with which this instance logs in to the other one, encrypted with the key of this instance */
    @Field(type = FieldType.Keyword)
    String outboundToken;

    @Field(type = FieldType.Double)
    Instant createdAt;

    @Field(type = FieldType.Boolean)
    boolean paused;

    /**
     * Whether the coordinator fetches the albums of the other instance. Off until somebody switches it on, so that a
     * new pairing does not start to copy hundreds of albums to an instance that has little room.
     */
    @Field(type = FieldType.Boolean)
    Boolean syncEnabled;

    /**
     * How many of the albums that this instance does not have yet are taken, the newest first (by the time of their
     * last commit); null = all. Albums that exist here are always kept up to date, and none is ever removed.
     */
    @Field(type = FieldType.Integer)
    Integer newAlbumLimit;

    /** Albums that this instance does not have yet are taken only when their last commit is not older; null = any. */
    @Field(type = FieldType.Double)
    Instant newAlbumsSince;

    /** How many albums are fetched from this instance at the same time; null = the setting of the coordinator. */
    @Field(type = FieldType.Integer)
    Integer parallelTransfers;

    /**
     * A wrapper, not a primitive: a pairing that was stored before the sync existed has no such field, and Spring Data
     * refuses to build the object with null for a primitive.
     */
    public boolean isSyncEnabled() {
        return Boolean.TRUE.equals(syncEnabled);
    }

    /** @return a long random token: letters and digits, 40 of them */
    public static String newToken() {
        final StringBuilder token = new StringBuilder(40);
        for (int i = 0; i < 40; i++)
            token.append(TOKEN_CHARS.charAt(RANDOM.nextInt(TOKEN_CHARS.length())));
        return token.toString();
    }

    /** The tokens are long random strings, so an unsalted SHA-256 is enough to keep them out of the index. */
    public static String hashToken(final String token) {
        try {
            return HexFormat.of()
                    .formatHex(MessageDigest.getInstance("SHA-256").digest(token.getBytes(StandardCharsets.UTF_8)));
        } catch (NoSuchAlgorithmException e) {
            throw new IllegalStateException(e);
        }
    }

    public boolean acceptsToken(final String token) {
        if (token == null || inboundTokenHash == null)
            return false;
        return MessageDigest.isEqual(inboundTokenHash.getBytes(StandardCharsets.UTF_8),
                hashToken(token).getBytes(StandardCharsets.UTF_8));
    }

    /**
     * The identity of the other instance in this one: it may read every album (including {@code .meta}), but nothing
     * else. It is never stored: users are a copy of the {@code .meta} repository, a stored user that is not in it is
     * removed again.
     */
    public User asUser() {
        return User.builder().id(id).authentications(Collections.emptySet()).visibleAlbums(Collections.emptySet())
                .groupMembership(Collections.emptySet()).readAll(true)
                // the download counters use the e-mail as the tag "user": "peer:<name>" tells the instances apart there
                .userData(PersonalUserData.builder().name("Gegenstelle " + name).email("peer:" + name)
                        .comment("Gegenstelle").build())
                .build();
    }
}
