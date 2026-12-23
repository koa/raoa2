package ch.bergturbenthal.raoa.libs.sync;

import java.util.List;
import java.util.UUID;

/**
 * What an instance tells a paired one when albums have a new state ("album X has a new state"): only the ids. The other
 * instance does not trust the list for anything but the log, it starts a run that looks at every album.
 */
public record ChangeNotice(List<UUID> albums) {
    /** a notice names at most this many albums (the rest is only counted by the receiver) */
    public static final int MAX_ALBUMS = 500;

    public ChangeNotice {
        albums = albums == null ? List.of() : List.copyOf(albums);
    }
}
