package ch.bergturbenthal.raoa.coordinator.model;

import lombok.Data;
import org.springframework.boot.context.properties.ConfigurationProperties;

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
}
