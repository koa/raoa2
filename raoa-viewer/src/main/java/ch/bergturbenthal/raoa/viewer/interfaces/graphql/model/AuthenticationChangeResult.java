package ch.bergturbenthal.raoa.viewer.interfaces.graphql.model;

import ch.bergturbenthal.raoa.viewer.model.graphql.UserReference;
import lombok.Value;

/** Result of linking a login of an identity provider to an existing user, or of removing it again. */
@Value
public class AuthenticationChangeResult {
    UserReference user;
    AuthenticationChangeError error;

    public static AuthenticationChangeResult ok(final UserReference user) {
        return new AuthenticationChangeResult(user, null);
    }

    public static AuthenticationChangeResult failed(final AuthenticationChangeError error) {
        return new AuthenticationChangeResult(null, error);
    }

    public enum AuthenticationChangeError {
        /** the caller may not manage users */
        NOT_ALLOWED,
        /** there is no pending request for this login */
        REQUEST_NOT_FOUND,
        /** there is no such user */
        USER_NOT_FOUND,
        /** the login belongs to a user already */
        ALREADY_ASSIGNED,
        /** the user does not have this login */
        NOT_ASSIGNED,
        /** a user must keep at least one login */
        LAST_AUTHENTICATION
    }
}
