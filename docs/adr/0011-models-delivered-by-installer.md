# Models are delivered by our installer, not chosen or downloaded by the user

status: pending

Most DMs are not technical, so the app must work without the user finding or installing models from Hugging Face. A small installer detects the GPU and fetches only the matching tier's model from our own pinned, checksummed release assets, with a progress bar. Model files are split to stay under GitHub Releases' 2 GiB per-file limit. An all-in-one offline installer was rejected as unneeded.
