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
    /** Removal of previews of files and albums that do not exist any more, see ThumbnailCleanup. */
    private ThumbnailCleanup thumbnailCleanup = new ThumbnailCleanup();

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
}
