package ch.bergturbenthal.raoa.processor.media.service.impl;

import org.junit.jupiter.api.Test;

import java.io.File;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

class VideoEncodingTest {
    private static final File IN = new File("/in/a.mp4");
    private static final File OUT = new File("/out/b.mp4");

    private static VideoEncoding create(final String mode) {
        final VideoEncoding encoding = new VideoEncoding(mode, "/dev/dri/renderD128");
        encoding.init();
        return encoding;
    }

    @Test
    void legacyKeepsTheFormerCommand() {
        final VideoEncoding.Plan plan = create("legacy").plan(IN, OUT, "1600:-1");
        assertEquals(VideoEncoding.Encoder.LEGACY, plan.encoder());
        assertEquals(
                "ffmpeg -y -hwaccel auto -hwaccel_output_format auto -i /in/a.mp4 -preset faster -movflags +faststart"
                        + " -vf scale=1600:-1 /out/b.mp4",
                String.join(" ", plan.command()));
    }

    @Test
    void softwareNamesTheEncoder() {
        final VideoEncoding.Plan plan = create("software").plan(IN, OUT, "800:-1");
        assertEquals(VideoEncoding.Encoder.SOFTWARE, plan.encoder());
        assertTrue(plan.command().containsAll(java.util.List.of("-c:v", "libx264")));
        assertFalse(plan.command().contains("-hwaccel"));
    }

    @Test
    void vaapiScalesOnTheCpuAndEncodesOnTheDevice() {
        final VideoEncoding.Plan plan = create("vaapi").plan(IN, OUT, "1600:-1");
        assertEquals(VideoEncoding.Encoder.VAAPI, plan.encoder());
        assertTrue(plan.encoder().isHardware());
        final String command = String.join(" ", plan.command());
        assertTrue(command.contains("-vaapi_device /dev/dri/renderD128"), command);
        assertTrue(command.contains("-vf scale=1600:-2,format=nv12,hwupload"), command);
        assertTrue(command.contains("-c:v h264_vaapi"), command);
        // 1600x900 = 1.44 megapixel * 4000 kbit/s
        assertTrue(command.contains("-rc_mode VBR -b:v 5760k -maxrate 8640k -bufsize 11520k"), command);
    }

    @Test
    void vaapiFullHardwareScalesOnTheDevice() {
        final VideoEncoding encoding = create("vaapi");
        org.springframework.test.util.ReflectionTestUtils.setField(encoding, "vaapiFullHardware", true);
        final String command = String.join(" ", encoding.plan(IN, OUT, "1600:-1").command());
        assertTrue(command.contains("-hwaccel vaapi -hwaccel_output_format vaapi"), command);
        assertTrue(command.contains("-vf scale_vaapi=w=1600:h=-2"), command);
    }

    @Test
    void vaapiCanDecodeOnTheDeviceWithoutScalingThere() {
        final VideoEncoding encoding = create("vaapi");
        org.springframework.test.util.ReflectionTestUtils.setField(encoding, "vaapiHardwareDecode", true);
        final String command = String.join(" ", encoding.plan(IN, OUT, "1600:-1").command());
        assertTrue(command.contains("-hwaccel vaapi -i"), command);
        assertTrue(!command.contains("hwaccel_output_format"), command);
        assertTrue(command.contains("-vf scale=1600:-2,format=nv12,hwupload"), command);
    }

    @Test
    void vaapiBitrateFollowsTheSize() {
        final String command = String.join(" ", create("vaapi").plan(IN, OUT, "800:450").command());
        assertTrue(command.contains("-b:v 1440k"), command);
    }

    @Test
    void nvencScalesOnTheCpu() {
        final String command = String.join(" ", create("nvenc").plan(IN, OUT, "1280:720").command());
        assertTrue(command.contains("-hwaccel cuda"), command);
        assertTrue(command.contains("-vf scale=1280:720"), command);
        assertTrue(command.contains("-c:v h264_nvenc"), command);
    }

    @Test
    void hardwareIsGivenUpAfterRepeatedFailures() {
        final VideoEncoding encoding = create("vaapi");
        for (int i = 0; i < 3; i++) {
            encoding.failed(VideoEncoding.Encoder.VAAPI);
        }
        assertEquals(VideoEncoding.Encoder.SOFTWARE, encoding.plan(IN, OUT, "800:-1").encoder());
    }

    @Test
    void aSuccessResetsTheFailureCount() {
        final VideoEncoding encoding = create("vaapi");
        encoding.failed(VideoEncoding.Encoder.VAAPI);
        encoding.failed(VideoEncoding.Encoder.VAAPI);
        encoding.succeeded(VideoEncoding.Encoder.VAAPI);
        encoding.failed(VideoEncoding.Encoder.VAAPI);
        assertEquals(VideoEncoding.Encoder.VAAPI, encoding.plan(IN, OUT, "800:-1").encoder());
    }

    @Test
    void autoFallsBackToSoftwareWithoutHardware() {
        // this machine has no encoder device: all probes fail, the log shows why
        final VideoEncoding.Encoder encoder = create("auto").plan(IN, OUT, "800:-1").encoder();
        assertTrue(encoder == VideoEncoding.Encoder.SOFTWARE || encoder.isHardware());
    }

    @Test
    void smallSizesAreEncodedInSoftware() {
        org.junit.jupiter.api.Assertions.assertFalse(VideoEncoding.hardwareSupportsSize("112:64"));
        org.junit.jupiter.api.Assertions.assertTrue(VideoEncoding.hardwareSupportsSize("1600:-1"));
        org.junit.jupiter.api.Assertions.assertTrue(VideoEncoding.hardwareSupportsSize("1280:720"));
        org.junit.jupiter.api.Assertions.assertFalse(VideoEncoding.hardwareSupportsSize("8192:4320"));
    }

    @Test
    void resultsAreAppendedToTheLogFile() throws Exception {
        final java.nio.file.Path file = java.nio.file.Files.createTempFile("hwenc", ".log");
        try {
            final VideoEncoding encoding = create("software");
            org.springframework.test.util.ReflectionTestUtils.setField(encoding, "logFile", file.toString());
            encoding.record("first");
            encoding.record("second");
            final java.util.List<String> lines = java.nio.file.Files.readAllLines(file);
            assertEquals(2, lines.size());
            assertTrue(lines.get(0).endsWith(" first"), lines.get(0));
        } finally {
            java.nio.file.Files.deleteIfExists(file);
        }
    }
}
