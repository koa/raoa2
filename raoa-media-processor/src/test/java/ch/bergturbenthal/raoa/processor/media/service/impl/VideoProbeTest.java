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
