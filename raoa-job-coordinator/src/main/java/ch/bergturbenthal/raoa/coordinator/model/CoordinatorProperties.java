package ch.bergturbenthal.raoa.coordinator.model;

import lombok.Data;
import org.springframework.boot.context.properties.ConfigurationProperties;

import java.time.Duration;
import java.util.List;

@ConfigurationProperties(prefix = "raoa.coordinator")
@Data
public class CoordinatorProperties {
    private int concurrentProcessingImages = 10;
    private int concurrentProcessingAlbums = 2;
    private String mediaProcessorTemplate;
    /** Command of the media processor when it runs as local process (profile "local"). */
    private List<String> localProcessorCommand = List.of();
    /** Extended resource (one unit) that a job for a video file requests; empty = none. */
    private String videoResourceName = "devic.es/video";
    /**
     * How long a pod of a media processor job may run (counted from the start of the pod, not from the creation of the
     * job: a job that waits for the video device does not count). Kubernetes ends the pod after this time
     * (activeDeadlineSeconds) and the job fails; a pod that is still running a quarter of an hour later (the node is
     * gone) makes the coordinator delete the job.
     */
    private Duration jobDeadline = Duration.ofHours(3);
    /** Removal of previews of files and albums that do not exist any more, see ThumbnailCleanup. */
    private ThumbnailCleanup thumbnailCleanup = new ThumbnailCleanup();
    /** Repack of the repositories in this process, with a check of every new pack (RepackService). */
    private Repack repack = new Repack();

    /** Synchronization of the albums with the paired instances, see PeerSyncService. */
    private Sync sync = new Sync();

    @Data
    public static class Sync {
        /** The master switch; a pairing synchronizes only when it has been switched on on its page as well. */
        private boolean enabled = true;
        /** Pause between the end of a run and the start of the next one. */
        private Duration interval = Duration.ofMinutes(10);
        /** Albums fetched at the same time from one instance, if the pairing has no setting of its own. */
        private int parallelTransfers = 2;
        /** Attempts per album and run. */
        private int attempts = 3;
        /** Pause before the second attempt (then fourfold). */
        private Duration retryPause = Duration.ofSeconds(15);
        /** Time between two looks for news from paired instances (and for new commits of this instance). */
        private Duration changeCheck = Duration.ofSeconds(10);
        /** At least this long between the start of two runs with one pairing that news starts. */
        private Duration minGap = Duration.ofSeconds(30);
        /** Time between two looks at the albums of this instance, to tell paired instances about a new state. */
        private Duration notifyCheck = Duration.ofSeconds(30);
    }

    @Data
    public static class ThumbnailCleanup {
        private boolean enabled = true;
        /** Only log and count what would be deleted. Switch off (false) when the numbers look right. */
        private boolean dryRun = true;
        /** Time between two runs. */
        private Duration interval = Duration.ofHours(6);
        /** Files younger than this are never deleted (a preview may belong to a commit that is not visible yet). */
        private Duration minAge = Duration.ofHours(24);
    }

    @Data
    public static class Repack {
        /** Off by default: the cron job of the chart does the same without the check (helm repack.inCoordinator). */
        private boolean enabled = false;
        /** Time from the end of a run to the start of the next one. */
        private Duration interval = Duration.ofHours(1);
        /** More packs than this, and the repository is packed into one again (with a bitmap). */
        private int maxPacks = 5;
        /**
         * Unreachable loose objects older than this are deleted (once per {@link #pruneInterval}), in the format of git
         * ({@code 1.day.ago}, {@code 2.weeks.ago}, a date): the same value as the cron job of the chart
         * ({@code repack.pruneExpire}). It has to be longer than the longest push or commit.
         */
        private String pruneExpire = "1.day.ago";
        private Duration pruneInterval = Duration.ofDays(1);
        /** Wait after the lock is written before looking for leases (clocks and caches of the nodes). */
        private Duration settleTime = Duration.ofSeconds(2);
    }
}
