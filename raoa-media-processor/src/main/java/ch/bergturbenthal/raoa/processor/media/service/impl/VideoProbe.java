package ch.bergturbenthal.raoa.processor.media.service.impl;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.time.Instant;
import java.time.ZoneId;
import java.time.format.DateTimeFormatter;
import java.time.format.DateTimeParseException;
import java.util.Comparator;
import java.util.Optional;
import java.util.TimeZone;
import java.util.concurrent.TimeUnit;
import lombok.extern.slf4j.Slf4j;
import org.apache.tika.metadata.Metadata;
import org.apache.tika.metadata.TIFF;
import org.apache.tika.metadata.TikaCoreProperties;
import org.apache.tika.metadata.XMPDM;

/**
 * What Tika does not find in some video containers (mkv: no size, no duration, no time), asked from ffprobe and, for
 * the recording time of an AVCHD camcorder, from exiftool.
 * <p>
 * An old camcorder (.mts) writes the recording time into the h264 stream (the MDPM data of each picture), where a
 * remuxed mkv still has it, but exiftool reads it only from a transport stream: a few seconds of the video are copied
 * into one and exiftool reads that.
 */
@Slf4j
final class VideoProbe {
    /** The recording time as the camera wrote it: local time without a zone, like the exif time of a photo. */
    private static final DateTimeFormatter LOCAL = DateTimeFormatter.ofPattern("yyyy-MM-dd'T'HH:mm:ss");

    record Info(Optional<Integer> width, Optional<Integer> height, Optional<Duration> duration,
            Optional<Instant> created) {
    }

    private VideoProbe() {
    }

    /** Fills what is missing in the metadata of a video. */
    static void complete(final File file, final Metadata metadata, final TimeZone zone) {
        final boolean noSize = metadata.get(TIFF.IMAGE_WIDTH) == null && metadata.get("Image Width") == null;
        final boolean noDuration = metadata.get(XMPDM.DURATION) == null && metadata.get("Media Duration") == null;
        final boolean noTime = metadata.get(TikaCoreProperties.CREATED) == null
                && metadata.get("Media Create Date") == null;
        if (!noSize && !noDuration && !noTime)
            return;
        final Info info = probe(file);
        if (noSize && info.width().isPresent() && info.height().isPresent()) {
            metadata.set(TIFF.IMAGE_WIDTH, info.width().get());
            metadata.set(TIFF.IMAGE_LENGTH, info.height().get());
        }
        if (noDuration)
            info.duration().ifPresent(d -> metadata.set(XMPDM.DURATION, Double.toString(d.toMillis() / 1000.0)));
        if (noTime) {
            // the time of the container is UTC; the stored one is read in the zone of the instance like an exif time
            Optional<String> time = info.created().map(instant -> LOCAL.format(instant.atZone(zone.toZoneId())));
            if (time.isEmpty())
                time = cameraTime(file);
            time.ifPresent(t -> metadata.set(TikaCoreProperties.CREATED, t));
        }
    }

    static Info probe(final File file) {
        final String output = run(30, "ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
                "stream=width,height:stream_tags=creation_time:format=duration:format_tags=creation_time", "-of",
                "default=noprint_wrappers=1", file.getAbsolutePath()).orElse("");
        Optional<Integer> width = Optional.empty();
        Optional<Integer> height = Optional.empty();
        Optional<Duration> duration = Optional.empty();
        Optional<Instant> created = Optional.empty();
        for (final String line : output.split("\n")) {
            final int eq = line.indexOf('=');
            if (eq < 0)
                continue;
            final String key = line.substring(0, eq).trim();
            final String value = line.substring(eq + 1).trim();
            switch (key) {
                case "width" -> width = positive(value);
                case "height" -> height = positive(value);
                case "duration" -> duration = seconds(value);
                case "TAG:creation_time" -> {
                    if (created.isEmpty())
                        created = instant(value);
                }
                default -> {
                }
            }
        }
        return new Info(width, height, duration, created);
    }

    /** Width and height of the first video stream (empty if it cannot be read). */
    static Optional<int[]> size(final File file) {
        final Info info = probe(file);
        if (info.width().isPresent() && info.height().isPresent())
            return Optional.of(new int[] { info.width().get(), info.height().get() });
        return Optional.empty();
    }

    /** The recording time of an AVCHD camera (local time as the camera shows it), if the stream has one. */
    static Optional<String> cameraTime(final File file) {
        Path dir = null;
        try {
            dir = Files.createTempDirectory("raoa-probe");
            final Path ts = dir.resolve("start.ts");
            // a few seconds are enough: every picture carries the time
            if (run(60, "ffmpeg", "-v", "error", "-y", "-i", file.getAbsolutePath(), "-t", "3", "-map", "0:v:0", "-c",
                    "copy", "-f", "mpegts", ts.toString()).isEmpty() || !Files.exists(ts))
                return Optional.empty();
            final String out = run(60, "exiftool", "-ee3", "-s3", "-d", "%Y-%m-%dT%H:%M:%S", "-DateTimeOriginal",
                    ts.toString()).orElse("");
            return out.lines().map(String::trim).filter(l -> l.matches("\\d{4}-\\d{2}-\\d{2}T\\d{2}:\\d{2}:\\d{2}"))
                    .findFirst();
        } catch (IOException e) {
            log.warn("Cannot read the camera time of {}", file, e);
            return Optional.empty();
        } finally {
            if (dir != null)
                deleteTree(dir);
        }
    }

    private static Optional<Integer> positive(final String value) {
        try {
            final int number = Integer.parseInt(value);
            return number > 0 ? Optional.of(number) : Optional.empty();
        } catch (NumberFormatException e) {
            return Optional.empty();
        }
    }

    private static Optional<Duration> seconds(final String value) {
        try {
            final double seconds = Double.parseDouble(value);
            return seconds > 0 ? Optional.of(Duration.ofMillis(Math.round(seconds * 1000))) : Optional.empty();
        } catch (NumberFormatException e) {
            return Optional.empty();
        }
    }

    private static Optional<Instant> instant(final String value) {
        try {
            return Optional.of(Instant.parse(value));
        } catch (DateTimeParseException e) {
            try {
                return Optional.of(
                        java.time.LocalDateTime.parse(value.replace(' ', 'T')).atZone(ZoneId.of("UTC")).toInstant());
            } catch (DateTimeParseException ex) {
                return Optional.empty();
            }
        }
    }

    /** Output of a program (empty if it does not exist, fails or takes longer than the limit). */
    private static Optional<String> run(final int seconds, final String... command) {
        try {
            final Process process = new ProcessBuilder(command).redirectErrorStream(false).start();
            process.getOutputStream().close();
            // nobody reads stderr: discard it so the program cannot block on a full pipe
            process.getErrorStream().close();
            final String output = new String(process.getInputStream().readAllBytes(), StandardCharsets.UTF_8);
            if (!process.waitFor(seconds, TimeUnit.SECONDS)) {
                process.destroyForcibly();
                return Optional.empty();
            }
            return process.exitValue() == 0 ? Optional.of(output) : Optional.empty();
        } catch (IOException e) {
            log.debug("Cannot run {}: {}", command[0], e.getMessage());
            return Optional.empty();
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            return Optional.empty();
        }
    }

    private static void deleteTree(final Path dir) {
        try (var files = Files.walk(dir)) {
            for (final Path path : (Iterable<Path>) files.sorted(Comparator.reverseOrder())::iterator)
                Files.deleteIfExists(path);
        } catch (IOException e) {
            log.debug("Cannot remove {}", dir, e);
        }
    }
}
