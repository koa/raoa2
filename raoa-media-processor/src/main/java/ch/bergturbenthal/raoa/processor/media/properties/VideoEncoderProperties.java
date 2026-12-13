package ch.bergturbenthal.raoa.processor.media.properties;

import lombok.Data;
import org.springframework.boot.context.properties.ConfigurationProperties;

import java.io.File;
import java.time.Duration;

/**
 * Settings of the video encoding of the media processor (EXPERIMENTAL except for {@link Mode#LEGACY}), see
 * {@code VideoEncoding}.
 */
@Data
@ConfigurationProperties(prefix = "raoa.processor")
public class VideoEncoderProperties {
    /** How the videos are encoded. */
    public enum Mode {
        /** the former behaviour: {@code -hwaccel auto} and the default software encoder */
        LEGACY,
        /** explicit libx264 */
        SOFTWARE, VAAPI, NVENC, QSV,
        /** probes nvenc, vaapi and qsv with a short test encode and takes the first that works */
        AUTO
    }

    private Mode videoEncoder = Mode.LEGACY;
    /** render node of the vaapi encoder */
    private File vaapiDevice = new File("/dev/dri/renderD128");
    /**
     * Target bitrate of the vaapi encoder in kbit/s per megapixel (average, with 50 percent headroom). The default
     * gives about 1.4 Mbit/s for 800x450 and 8 Mbit/s for full hd. 0 or less switches to a constant quantizer (qp 24).
     */
    private int vaapiKbpsPerMegapixel = 4000;
    /** Decode and scale on the card as well. Hangs at 1280x720 and above on the amd igpu of the dev environment. */
    private boolean vaapiFullHardware = false;
    /** Let the card decode as well in the hybrid chain (the frames return to the cpu for scaling). */
    private boolean vaapiHwDecode = false;
    /** A hardware encode that writes no progress for this long is killed and redone in software (at least 10 s). */
    private Duration hwencStallTimeout = Duration.ofSeconds(120);
    /**
     * File that collects the results of the encodes, unset for none. The media processor runs as short-lived job whose
     * pod is deleted at the end, so the results of a test run belong on a persistent volume.
     */
    private File hwencLogFile;

    /** An empty value (e.g. from an unset helm value) means no log file, not the file "". */
    public void setHwencLogFile(final File hwencLogFile) {
        this.hwencLogFile = hwencLogFile == null || hwencLogFile.getPath().isBlank() ? null : hwencLogFile;
    }
}
