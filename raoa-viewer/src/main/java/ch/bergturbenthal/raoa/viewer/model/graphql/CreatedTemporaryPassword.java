package ch.bergturbenthal.raoa.viewer.model.graphql;

import java.time.OffsetDateTime;
import java.time.ZoneOffset;
import java.util.UUID;
import lombok.Value;

@Value
public class CreatedTemporaryPassword {
    UUID userId;
    String title;
    String password;
    OffsetDateTime validUntil;

    // the model only holds the hash, so the plain password is passed in once at creation
    public static CreatedTemporaryPassword from(ch.bergturbenthal.raoa.elastic.model.TemporaryPassword model,
            String plainPassword) {
        return new CreatedTemporaryPassword(model.getUserId(), model.getTitle(), plainPassword,
                model.getValidUntil().atOffset(ZoneOffset.UTC));
    }
}
