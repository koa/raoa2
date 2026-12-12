package ch.bergturbenthal.raoa.processor.media.service.impl;

import jakarta.annotation.PostConstruct;
import lombok.extern.slf4j.Slf4j;
import org.springframework.beans.factory.annotation.Value;
import org.springframework.stereotype.Component;

import java.io.BufferedReader;
import java.io.File;
import java.io.IOException;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;

/**
 * Chooses how videos are encoded. EXPERIMENTAL: everything except {@code legacy} (the former behaviour and the default)
 * is meant for tests on a machine with an encoder device, and logs a lot (prefix {@code [hwenc]}).
 * <p>
 * {@code raoa.processor.video-encoder}: {@code legacy} (as before: {@code -hwaccel auto}, software encoder),
 * {@code software} (explicit libx264), {@code vaapi}, {@code nvenc}, {@code qsv}, or {@code auto} (probes nvenc, vaapi
 * and qsv with a one second test encode and takes the first that works). If a hardware encode fails, the video is
 * encoded in software, and after {@value #MAX_HW_FAILURES} failures in a row the hardware encoder is not used any more.
 */
@Slf4j
@Component
public class VideoEncoding {
    private static final int MAX_HW_FAILURES = 3;
    private static final Duration PROBE_TIMEOUT = Duration.ofSeconds(60);
    private static final String TEST_SOURCE = "testsrc=duration=1:size=640x360:rate=25";

    public enum Encoder {
        LEGACY, SOFTWARE, VAAPI, NVENC, QSV;

        public boolean isHardware() {
            return this == VAAPI || this == NVENC || this == QSV;
        }
    }

    /** The command to run and the encoder it uses. */
    public record Plan(Encoder encoder, List<String> command) {
    }

    private final String mode;
    private static final int HW_MIN_SIZE = 128;
    private static final int HW_MAX_SIZE = 4096;
    private final String vaapiDevice;
    /**
     * target bitrate of the vaapi encoder in kbit/s per megapixel (average, with 50 percent headroom). The default
     * gives about 1.4 Mbit/s for 800x450 and 8 Mbit/s for full hd. 0 or less switches to a constant quantizer (qp 24),
     * which produced previews of a third of the source size.
     */
    /** a hardware encode that writes no progress for this long (seconds) is killed and redone in software */
    @Value("${raoa.processor.hwenc-stall-timeout-seconds:120}")
    private int stallTimeoutSeconds = 120;

    /** decode and scale on the card as well; hangs at 1280x720 and above on the amd igpu of the dev environment */
    @Value("${raoa.processor.vaapi-full-hardware:false}")
    private boolean vaapiFullHardware = false;

    /** let the card decode as well in the hybrid chain (frames return to the cpu for scaling) */
    @Value("${raoa.processor.vaapi-hw-decode:false}")
    private boolean vaapiHardwareDecode = false;

    @Value("${raoa.processor.hwenc-log-file:}")
    private String logFile = "";

    @Value("${raoa.processor.vaapi-kbps-per-megapixel:4000}")
    private int vaapiKbpsPerMegapixel = 4000;
    private final AtomicReference<Encoder> selected = new AtomicReference<>(Encoder.LEGACY);
    private final AtomicInteger hardwareFailures = new AtomicInteger();

    public VideoEncoding(@Value("${raoa.processor.video-encoder:legacy}") final String mode,
            @Value("${raoa.processor.vaapi-device:/dev/dri/renderD128}") final String vaapiDevice) {
        this.mode = mode.trim().toLowerCase();
        this.vaapiDevice = vaapiDevice;
    }

    @PostConstruct
    void init() {
        log.info("[hwenc] video-encoder={} vaapi-device={}", mode, vaapiDevice);
        switch (mode) {
            case "legacy" -> selected.set(Encoder.LEGACY);
            case "software" -> selected.set(Encoder.SOFTWARE);
            case "vaapi" -> {
                logDiagnostics();
                selected.set(Encoder.VAAPI);
            }
            case "nvenc" -> {
                logDiagnostics();
                selected.set(Encoder.NVENC);
            }
            case "qsv" -> {
                logDiagnostics();
                selected.set(Encoder.QSV);
            }
            case "auto" -> {
                logDiagnostics();
                selected.set(probe());
            }
            default -> {
                log.warn("[hwenc] unknown video-encoder '{}', using legacy", mode);
                selected.set(Encoder.LEGACY);
            }
        }
        log.info("[hwenc] selected encoder: {}", selected.get());
        record("selected encoder " + selected.get() + " (mode " + mode + ", device " + vaapiDevice + ")");
    }

    public Plan plan(final File input, final File output, final String scale) {
        Encoder encoder = selected.get();
        if (encoder.isHardware() && !hardwareSupportsSize(scale)) {
            // e.g. the amd encoder refuses everything below 128 pixels, and the smallest preview is 112x64
            log.debug("[hwenc] {} does not support the size {}, encoding in software", encoder, scale);
            encoder = Encoder.SOFTWARE;
        }
        return new Plan(encoder, command(encoder, input, output, scale));
    }

    /** The hardware encoders accept only a limited size range (amd: 128 to 4096 pixels on each side). */
    static boolean hardwareSupportsSize(final String scale) {
        for (final String part : scale.split(":")) {
            try {
                final int value = Integer.parseInt(part.trim());
                if (value > 0 && (value < HW_MIN_SIZE || value > HW_MAX_SIZE)) {
                    return false;
                }
            } catch (NumberFormatException ex) {
                // -1 or an expression: the other side decides
            }
        }
        return true;
    }

    /** The command for the software fallback of a failed hardware encode. */
    public Plan softwarePlan(final File input, final File output, final String scale) {
        return new Plan(Encoder.SOFTWARE, command(Encoder.SOFTWARE, input, output, scale));
    }

    public void succeeded(final Encoder encoder) {
        if (encoder.isHardware()) {
            hardwareFailures.set(0);
        }
    }

    public void failed(final Encoder encoder) {
        if (encoder.isHardware() && hardwareFailures.incrementAndGet() >= MAX_HW_FAILURES
                && selected.compareAndSet(encoder, Encoder.SOFTWARE)) {
            log.warn("[hwenc] {} failed {} times in a row, switching to software encoding", encoder, MAX_HW_FAILURES);
            record(encoder + " failed " + MAX_HW_FAILURES + " times in a row, switching to software encoding");
        }
    }

    public Duration stallTimeout() {
        return Duration.ofSeconds(Math.max(10, stallTimeoutSeconds));
    }

    /**
     * Appends a line to {@code raoa.processor.hwenc-log-file} (if set). The media processor runs as a short-lived job
     * whose pod is deleted at the end, so the results of a test run are kept on a persistent volume.
     */
    public synchronized void record(final String text) {
        if (logFile == null || logFile.isBlank()) {
            return;
        }
        try {
            java.nio.file.Files.writeString(java.nio.file.Path.of(logFile),
                    java.time.Instant.now() + " " + text + System.lineSeparator(), StandardCharsets.UTF_8,
                    java.nio.file.StandardOpenOption.CREATE, java.nio.file.StandardOpenOption.APPEND);
        } catch (IOException | RuntimeException ex) {
            log.warn("[hwenc] cannot write {}: {}", logFile, ex.toString());
        }
    }

    /** bitrate from the size of the picture; the height is estimated as 16:9 when only the width is given */
    private List<String> vaapiRateControl(final String scale) {
        if (vaapiKbpsPerMegapixel <= 0) {
            return List.of("-qp", "24");
        }
        final String[] parts = scale.split(":");
        final double width = parseSize(parts[0], 0);
        if (width <= 0) {
            return List.of("-qp", "24");
        }
        final double height = parts.length > 1 ? parseSize(parts[1], width * 9 / 16) : width * 9 / 16;
        final int kbps = (int) Math.max(200, width * height / 1_000_000 * vaapiKbpsPerMegapixel);
        return List.of("-rc_mode", "VBR", "-b:v", kbps + "k", "-maxrate", kbps * 3 / 2 + "k", "-bufsize",
                kbps * 2 + "k");
    }

    private static double parseSize(final String value, final double fallback) {
        try {
            final int size = Integer.parseInt(value.trim());
            return size > 0 ? size : fallback;
        } catch (NumberFormatException ex) {
            return fallback;
        }
    }

    private List<String> command(final Encoder encoder, final File input, final File output, final String scale) {
        final String in = input.getAbsolutePath();
        final String out = output.getAbsolutePath();
        // vaapi and qsv scale on the device, which wants an even size instead of -1
        final String hwScale = scale.replace("-1", "-2");
        final String hwSize = "w=" + hwScale.split(":")[0] + ":h=" + hwScale.split(":")[1];
        return switch (encoder) {
            case LEGACY -> List.of("ffmpeg", "-y", "-hwaccel", "auto", "-hwaccel_output_format", "auto", "-i", in,
                    "-preset", "faster", "-movflags", "+faststart", "-vf", "scale=" + scale, out);
            case SOFTWARE -> List.of("ffmpeg", "-y", "-nostdin", "-i", in, "-c:v", "libx264", "-preset", "faster",
                    "-movflags", "+faststart", "-vf", "scale=" + scale, out);
            case VAAPI -> {
                final List<String> command = new ArrayList<>(
                        List.of("ffmpeg", "-y", "-nostdin", "-vaapi_device", vaapiDevice));
                if (vaapiFullHardware) {
                    // decoding, scaling and encoding on the card: fast, but it hangs on the amd igpu at 1280x720 and
                    // above (scale_vaapi into h264_vaapi)
                    command.addAll(List.of("-hwaccel", "vaapi", "-hwaccel_output_format", "vaapi", "-i", in, "-vf",
                            "scale_vaapi=" + hwSize));
                } else {
                    // decoding and scaling on the cpu, only the encoder runs on the card. With vaapi-hw-decode the card
                    // decodes as well, and the frames come back to the cpu for scaling (no scale_vaapi)
                    if (vaapiHardwareDecode) {
                        command.addAll(List.of("-hwaccel", "vaapi"));
                    }
                    command.addAll(List.of("-i", in, "-vf", "scale=" + hwScale + ",format=nv12,hwupload"));
                }
                command.addAll(List.of("-c:v", "h264_vaapi"));
                command.addAll(vaapiRateControl(scale));
                command.addAll(List.of("-movflags", "+faststart", out));
                yield command;
            }
            // decoding on the card, the scaling stays on the cpu: works with every ffmpeg build that has nvenc
            case NVENC -> List.of("ffmpeg", "-y", "-nostdin", "-hwaccel", "cuda", "-i", in, "-vf", "scale=" + scale,
                    "-c:v", "h264_nvenc", "-preset", "p4", "-cq", "24", "-movflags", "+faststart", out);
            case QSV -> List.of("ffmpeg", "-y", "-nostdin", "-hwaccel", "qsv", "-hwaccel_output_format", "qsv", "-i",
                    in, "-vf", "scale_qsv=" + hwSize, "-c:v", "h264_qsv", "-preset", "faster", "-movflags",
                    "+faststart", out);
        };
    }

    // ---- diagnostics and probing (only for the experimental modes) ----

    private void logDiagnostics() {
        run("ffmpeg version", List.of("ffmpeg", "-hide_banner", "-version"), 1);
        run("ffmpeg hwaccels", List.of("ffmpeg", "-hide_banner", "-hwaccels"), 0);
        run("ffmpeg h264 encoders", List.of("sh", "-c", "ffmpeg -hide_banner -encoders 2>&1 | grep -E 'h264|264'"), 0);
        run("devices", List.of("sh", "-c", "ls -l /dev/dri /dev/nvidia* 2>&1; id"), 0);
        run("nvidia-smi", List.of("sh", "-c", "command -v nvidia-smi >/dev/null && nvidia-smi -L || echo none"), 0);
        run("vainfo", List.of("sh", "-c", "command -v vainfo >/dev/null && vainfo --display drm --device " + vaapiDevice
                + " 2>&1 | head -30 || echo none"), 0);
    }

    private Encoder probe() {
        final List<Encoder> candidates = List.of(Encoder.NVENC, Encoder.VAAPI, Encoder.QSV);
        for (final Encoder candidate : candidates) {
            final List<String> command = switch (candidate) {
                case NVENC -> List.of("ffmpeg", "-hide_banner", "-nostdin", "-f", "lavfi", "-i", TEST_SOURCE, "-c:v",
                        "h264_nvenc", "-f", "null", "-");
                case VAAPI -> List.of("ffmpeg", "-hide_banner", "-nostdin", "-vaapi_device", vaapiDevice, "-f", "lavfi",
                        "-i", TEST_SOURCE, "-vf", "format=nv12,hwupload", "-c:v", "h264_vaapi", "-f", "null", "-");
                case QSV -> List.of("ffmpeg", "-hide_banner", "-nostdin", "-init_hw_device", "qsv=hw",
                        "-filter_hw_device", "hw", "-f", "lavfi", "-i", TEST_SOURCE, "-vf",
                        "format=nv12,hwupload=extra_hw_frames=64", "-c:v", "h264_qsv", "-f", "null", "-");
                default -> throw new IllegalStateException();
            };
            final int exit = run("probe " + candidate, command, 0);
            if (exit == 0) {
                log.info("[hwenc] probe {} succeeded", candidate);
                return candidate;
            }
            log.warn("[hwenc] probe {} failed (exit {})", candidate, exit);
        }
        log.warn("[hwenc] no hardware encoder works, using software encoding");
        return Encoder.SOFTWARE;
    }

    /** Runs a command, logs its whole output and returns the exit code (-1 if it cannot be run). */
    private int run(final String title, final List<String> command, final int maxLogLines) {
        final long start = System.nanoTime();
        try {
            final Process process = new ProcessBuilder(new ArrayList<>(command)).redirectErrorStream(true).start();
            final List<String> lines = new ArrayList<>();
            final Thread reader = new Thread(() -> {
                try (BufferedReader r = new BufferedReader(
                        new InputStreamReader(process.getInputStream(), StandardCharsets.UTF_8))) {
                    String line;
                    while ((line = r.readLine()) != null) {
                        synchronized (lines) {
                            lines.add(line);
                        }
                    }
                } catch (IOException e) {
                    // the process ended
                }
            });
            reader.start();
            if (!process.waitFor(PROBE_TIMEOUT.toSeconds(), TimeUnit.SECONDS)) {
                process.destroyForcibly();
                log.warn("[hwenc] {}: timeout after {}", title, PROBE_TIMEOUT);
                return -1;
            }
            reader.join(2000);
            final int exit = process.exitValue();
            final List<String> copy;
            synchronized (lines) {
                copy = new ArrayList<>(lines);
            }
            final List<String> shown = maxLogLines > 0 && copy.size() > maxLogLines ? copy.subList(0, maxLogLines)
                    : copy;
            log.info("[hwenc] {}: exit {} in {} ms, command: {}\n{}", title, exit,
                    (System.nanoTime() - start) / 1_000_000, String.join(" ", command), String.join("\n", shown));
            record(title + ": exit " + exit + ", command: " + String.join(" ", command) + "\n"
                    + String.join("\n", shown));
            return exit;
        } catch (IOException e) {
            log.warn("[hwenc] {}: cannot run {}: {}", title, Arrays.toString(command.toArray()), e.toString());
            return -1;
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            return -1;
        }
    }
}
