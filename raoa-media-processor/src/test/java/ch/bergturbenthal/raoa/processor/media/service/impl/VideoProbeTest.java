package ch.bergturbenthal.raoa.processor.media.service.impl;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HexFormat;
import java.util.TimeZone;
import ch.bergturbenthal.raoa.libs.util.TikaUtil;
import org.apache.tika.metadata.Metadata;
import org.apache.tika.metadata.TIFF;
import org.apache.tika.metadata.TikaCoreProperties;
import org.apache.tika.metadata.XMPDM;
import org.junit.jupiter.api.Assumptions;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class VideoProbeTest {
    @TempDir
    Path dir;

    private static boolean has(final String program, final String arg) {
        try {
            final Process p = new ProcessBuilder(program, arg).redirectErrorStream(true).start();
            p.getInputStream().readAllBytes();
            return p.waitFor() == 0;
        } catch (IOException | InterruptedException e) {
            return false;
        }
    }

    /**
     * The SEI message of an AVCHD camcorder (JVC) with the MDPM data: recording time 2013-05-26 14:00:26. Nothing but
     * the date, the time and the make of the camera.
     */
    private static final byte[] MDPM_SEI = HexFormat.of()
            .parseHex("06052417ee8c60f84d11d98cd60800200c9a664d44504d0318002013051926140026e01104871180");

    /** A synthetic video whose h264 stream carries the camera time and that the container knows nothing about. */
    private File camcorderVideo() throws Exception {
        final Path raw = dir.resolve("raw.h264");
        final Process make = new ProcessBuilder("ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i",
                "testsrc=size=320x180:rate=25:duration=3", "-c:v", "libx264", "-bsf:v", "h264_mp4toannexb", "-f",
                "h264", raw.toString()).redirectErrorStream(true).start();
        make.getInputStream().readAllBytes();
        Assumptions.assumeTrue(make.waitFor() == 0, "no libx264");
        final byte[] stream = Files.readAllBytes(raw);
        // put the SEI in front of every slice (every picture of this stream has one slice)
        final ByteArrayOutputStream out = new ByteArrayOutputStream();
        int last = 0;
        for (int i = 0; i + 3 < stream.length; i++) {
            if (stream[i] == 0 && stream[i + 1] == 0 && stream[i + 2] == 1) {
                final int type = stream[i + 3] & 0x1f;
                out.write(stream, last, i - last);
                last = i;
                if (type == 1 || type == 5) {
                    out.write(new byte[] { 0, 0, 1 });
                    out.write(MDPM_SEI);
                }
            }
        }
        out.write(stream, last, stream.length - last);
        final Path withSei = dir.resolve("camcorder.h264");
        Files.write(withSei, out.toByteArray());
        final File file = dir.resolve("camcorder.mkv").toFile();
        final Process mux = new ProcessBuilder("ffmpeg", "-v", "error", "-y", "-f", "h264", "-framerate", "25", "-i",
                withSei.toString(), "-c", "copy", "-bsf:v", "setts=ts=N/25/TB_OUT", file.getAbsolutePath())
                        .redirectErrorStream(true).start();
        mux.getInputStream().readAllBytes();
        Assumptions.assumeTrue(mux.waitFor() == 0 && file.exists(), "no mkv");
        return file;
    }

    @Test
    void completesWhatTikaDidNotFindInAnMkv() throws Exception {
        Assumptions.assumeTrue(has("ffprobe", "-version") && has("ffmpeg", "-version") && has("exiftool", "-ver"),
                "no ffprobe, ffmpeg or exiftool");
        final File file = camcorderVideo();
        final Metadata metadata = new Metadata();
        VideoProbe.complete(file, metadata, TimeZone.getTimeZone("Europe/Zurich"));
        assertEquals("320", metadata.get(TIFF.IMAGE_WIDTH));
        assertEquals("180", metadata.get(TIFF.IMAGE_LENGTH));
        // the time of the camera as it is, local time: not converted and not the date of the file
        assertEquals("2013-05-26T14:00:26", metadata.get(TikaCoreProperties.CREATED));
        assertEquals(true, Double.parseDouble(metadata.get(XMPDM.DURATION)) > 2);
        // the only thing besides the time that this camera writes into the stream
        assertEquals("JVC", metadata.get(TIFF.EQUIPMENT_MAKE));
        assertNull(metadata.get(TIFF.EQUIPMENT_MODEL));
    }

    @Test
    void readsTheCameraDataOfAVideoThatTikaDoesNotKnow() throws Exception {
        Assumptions.assumeTrue(has("ffprobe", "-version") && has("ffmpeg", "-version") && has("exiftool", "-ver"),
                "no ffprobe, ffmpeg or exiftool");
        final File file = dir.resolve("phone.mp4").toFile();
        final Process make = new ProcessBuilder("ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i",
                "testsrc=size=320x180:rate=25:duration=2", "-c:v", "libx264", file.getAbsolutePath())
                        .redirectErrorStream(true).start();
        make.getInputStream().readAllBytes();
        Assumptions.assumeTrue(make.waitFor() == 0, "no libx264");
        final Process tag = new ProcessBuilder("exiftool", "-q", "-overwrite_original", "-XMP-tiff:Make=Acme",
                "-XMP-tiff:Model=Cam9", "-XMP-exifEX:LensModel=Lens 1.8", "-XMP-exif:FNumber=2.8",
                "-XMP-exif:ExposureTime=1/50", "-XMP-exif:FocalLength=5.5", "-XMP-exif:FocalLengthIn35mmFormat=30",
                "-XMP-exif:ISO=400", "-XMP-exif:GPSLatitude=47,30.0N", "-XMP-exif:GPSLongitude=8,40.0E",
                "-XMP-exif:DateTimeOriginal=2012:07:08 09:10:11", file.getAbsolutePath()).redirectErrorStream(true)
                        .start();
        tag.getInputStream().readAllBytes();
        Assumptions.assumeTrue(tag.waitFor() == 0, "exiftool cannot write xmp");
        final Metadata metadata = new Metadata();
        VideoProbe.complete(file, metadata, TimeZone.getTimeZone("Europe/Zurich"));
        assertEquals("Acme", TikaUtil.extractMake(metadata).orElseThrow());
        assertEquals("Cam9", TikaUtil.extractCameraModel(metadata).orElseThrow());
        assertEquals("Lens 1.8", TikaUtil.extractLensModel(metadata).orElseThrow());
        assertEquals(2.8, TikaUtil.extractFNumber(metadata).orElseThrow());
        assertEquals(0.02, TikaUtil.extractExposureTime(metadata).orElseThrow());
        assertEquals(5.5, TikaUtil.extractFocalLength(metadata).orElseThrow());
        assertEquals(30.0, TikaUtil.extractFocalLength35(metadata).orElseThrow());
        assertEquals(400, TikaUtil.extractIsoSpeed(metadata).orElseThrow());
        assertEquals(47.5, TikaUtil.extractLatitude(metadata).orElseThrow(), 0.001);
        assertEquals(8.6667, TikaUtil.extractLongitude(metadata).orElseThrow(), 0.001);
        assertEquals(
                java.time.LocalDateTime.of(2012, 7, 8, 9, 10, 11).atZone(java.time.ZoneId.of("Europe/Zurich"))
                        .toInstant(),
                TikaUtil.extractCreateTime(metadata, TimeZone.getTimeZone("Europe/Zurich")).orElseThrow());
    }

    @Test
    void anUprightVideoCountsWithItsShownSize() throws Exception {
        Assumptions.assumeTrue(has("ffprobe", "-version") && has("ffmpeg", "-version"), "no ffprobe or ffmpeg");
        final File plain = dir.resolve("plain.mp4").toFile();
        final File turned = dir.resolve("turned.mkv").toFile();
        final Process make = new ProcessBuilder("sh", "-c",
                "ffmpeg -v error -y -f lavfi -i testsrc=size=320x180:rate=25:duration=1 -c:v libx264 '"
                        + plain.getAbsolutePath() + "' && ffmpeg -v error -y -display_rotation 90 -i '"
                        + plain.getAbsolutePath() + "' -c copy '" + turned.getAbsolutePath() + "'")
                                .redirectErrorStream(true).start();
        make.getInputStream().readAllBytes();
        Assumptions.assumeTrue(make.waitFor() == 0 && turned.exists(), "cannot make a turned video");
        final Metadata metadata = new Metadata();
        VideoProbe.complete(turned, metadata, TimeZone.getTimeZone("UTC"));
        // stored as 320x180, shown upright: otherwise the preview would be squeezed into the wrong shape
        assertEquals("320", metadata.get(TIFF.IMAGE_WIDTH), "the stored size, as for a photo");
        assertEquals("180", metadata.get(TIFF.IMAGE_LENGTH));
        assertEquals(java.util.Optional.of(180), TikaUtil.extractTargetWidth(metadata), "the size as shown");
        assertEquals(java.util.Optional.of(320), TikaUtil.extractTargetHeight(metadata));
        assertEquals("180:320", DefaultProcessor.videoScale(1600, TikaUtil.extractTargetWidth(metadata),
                TikaUtil.extractTargetHeight(metadata)));
    }

    @Test
    void anUprightPhoneVideoWhoseSizeTikaReadsCountsWithItsShownSize() throws Exception {
        Assumptions.assumeTrue(has("ffprobe", "-version") && has("ffmpeg", "-version"), "no ffprobe or ffmpeg");
        final File plain = dir.resolve("lying.mp4").toFile();
        final File turned = dir.resolve("upright.mp4").toFile();
        final Process make = new ProcessBuilder("sh", "-c",
                "ffmpeg -v error -y -f lavfi -i testsrc=size=320x180:rate=25:duration=1 -c:v libx264 '"
                        + plain.getAbsolutePath() + "' && ffmpeg -v error -y -display_rotation 90 -i '"
                        + plain.getAbsolutePath() + "' -c copy '" + turned.getAbsolutePath() + "'")
                                .redirectErrorStream(true).start();
        make.getInputStream().readAllBytes();
        Assumptions.assumeTrue(make.waitFor() == 0 && turned.exists(), "cannot make a turned video");

        final Metadata upright = tika(turned);
        assertEquals("320", upright.get(TIFF.IMAGE_WIDTH), "Tika reads the stored size");
        VideoProbe.complete(turned, upright, TimeZone.getTimeZone("UTC"));
        assertEquals(java.util.Optional.of(180), TikaUtil.extractTargetWidth(upright));
        assertEquals(java.util.Optional.of(320), TikaUtil.extractTargetHeight(upright));
        assertEquals("180:320", DefaultProcessor.videoScale(1600, TikaUtil.extractTargetWidth(upright),
                TikaUtil.extractTargetHeight(upright)));

        final Metadata lying = tika(plain);
        VideoProbe.complete(plain, lying, TimeZone.getTimeZone("UTC"));
        assertEquals(null, lying.get(TIFF.ORIENTATION), "a video that is not turned stays as it is");
        assertEquals(java.util.Optional.of(320), TikaUtil.extractTargetWidth(lying));
    }

    private static Metadata tika(final File file) throws Exception {
        final Metadata metadata = new Metadata();
        try (var in = new java.io.FileInputStream(file)) {
            new org.apache.tika.parser.AutoDetectParser().parse(in, new org.xml.sax.helpers.DefaultHandler(), metadata,
                    new org.apache.tika.parser.ParseContext());
        }
        return metadata;
    }

    @Test
    void theTimeOfExiftoolIsTheLocalTimeOfTheCamera() {
        final java.time.ZoneId zurich = java.time.ZoneId.of("Europe/Zurich");
        assertEquals(java.util.Optional.of("2025-06-01T10:00:00"), VideoProbe.localTime("2025:06:01 10:00:00", zurich));
        // a phone that knows its zone: turned into the zone of the instance
        assertEquals(java.util.Optional.of("2025-06-01T10:00:00"),
                VideoProbe.localTime("2025:06:01 10:00:00+02:00", zurich));
        assertEquals(java.util.Optional.of("2025-06-01T16:00:00"),
                VideoProbe.localTime("2025:06:01 10:00:00-04:00", zurich));
        assertEquals(java.util.Optional.of("2025-06-01T10:00:00"),
                VideoProbe.localTime("2025:06:01 10:00:00.123+0000", zurich));
        // the MDPM data of a camcorder says +00:00 whatever its clock was set to: the camera's time as it is
        assertEquals(java.util.Optional.of("2013-05-26T14:00:26"),
                VideoProbe.localTime("2013:05:26 14:00:26+00:00", zurich));
        assertEquals(java.util.Optional.empty(), VideoProbe.localTime("0000:00:00 00:00:00", zurich));
        assertEquals(java.util.Optional.empty(), VideoProbe.localTime("unknown", zurich));
    }

    @Test
    void aProgramThatWritesWarningsStillGivesItsOutput() {
        // with a closed error pipe the shell would die of SIGPIPE at the warning and never print the result
        final var out = VideoProbe.run(10, "sh", "-c",
                "for i in 1 2 3 4 5; do echo warning >&2; sleep 0.1; done; echo result");
        assertEquals("result", out.orElseThrow().trim());
    }

    @Test
    void aProgramThatHangsIsEndedAtTheLimit() {
        final long start = System.nanoTime();
        final var out = VideoProbe.run(1, "sleep", "30");
        assertEquals(true, out.isEmpty());
        assertEquals(true, (System.nanoTime() - start) / 1_000_000_000L < 15, "ended at the limit");
    }

    @Test
    void aValueThatTikaUtilCannotReadCountsAsMissing() throws Exception {
        Assumptions.assumeTrue(has("ffprobe", "-version") && has("ffmpeg", "-version") && has("exiftool", "-ver"),
                "no ffprobe, ffmpeg or exiftool");
        final File file = camcorderVideo();
        final Metadata metadata = new Metadata();
        metadata.set(XMPDM.DURATION, "unknown");
        metadata.set(TikaCoreProperties.CREATED, "sometime");
        VideoProbe.complete(file, metadata, TimeZone.getTimeZone("Europe/Zurich"));
        // the unreadable texts are replaced by what ffprobe and exiftool found
        assertEquals(true, TikaUtil.extractVideoDuration(metadata).orElseThrow().toSeconds() >= 2);
        assertEquals(java.util.Optional.of(java.time.Instant.parse("2013-05-26T12:00:26Z")),
                TikaUtil.extractCreateTime(metadata, TimeZone.getTimeZone("Europe/Zurich")));
    }

    @Test
    void keepsWhatTikaFound() throws Exception {
        Assumptions.assumeTrue(has("ffprobe", "-version"), "no ffprobe");
        final Metadata metadata = new Metadata();
        metadata.set(TikaCoreProperties.CREATED, "2020-01-02T03:04:05");
        metadata.set(TIFF.IMAGE_WIDTH, 100);
        metadata.set(XMPDM.DURATION, "7.0");
        VideoProbe.complete(dir.resolve("none.mkv").toFile(), metadata, TimeZone.getTimeZone("UTC"));
        assertEquals("2020-01-02T03:04:05", metadata.get(TikaCoreProperties.CREATED));
        assertEquals("100", metadata.get(TIFF.IMAGE_WIDTH));
        assertNull(metadata.get(TIFF.IMAGE_LENGTH));
    }
}
