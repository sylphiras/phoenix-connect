-- Voice messages and transcripts.
ALTER TABLE attachments
    ADD COLUMN duration_secs     FLOAT            NULL,
    -- Up to 256 loudness samples (0-255), base64, for drawing the waveform.
    ADD COLUMN waveform          VARCHAR(400)     NULL,
    ADD COLUMN transcript        TEXT             NULL,
    -- 0 none, 1 working, 2 done, 3 failed
    ADD COLUMN transcript_status TINYINT UNSIGNED NOT NULL DEFAULT 0;

-- Bit flags; 8192 marks a voice message.
ALTER TABLE messages ADD COLUMN flags INT UNSIGNED NOT NULL DEFAULT 0;
