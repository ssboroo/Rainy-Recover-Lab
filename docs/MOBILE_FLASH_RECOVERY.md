# Mobile and flash recovery

Support SD/SDHC/SDXC, microSD, CF, CFexpress and USB flash through read-only disk images; prioritize FAT12/16/32 and exFAT, then NTFS and ext4. Image acquisition must be read-only with separate physical destination, retry budgets and bad-sector maps. Never format or repair the source.

Android: authorized MTP exports, user-provided backups and lawfully acquired images; distinguish logical exports from raw deleted-data access. Support ext4/F2FS image parsing as later milestones. Do not unlock bootloaders, root devices, bypass authentication or exploit devices. Modern encryption and discard may make deleted data unrecoverable.

iOS: parse user-authorized Finder/iTunes backups, including encrypted backups only with supplied password. Preserve backup originals. No passcode bypass or claims of raw access on arbitrary devices.

Prioritize photos, videos, contacts, documents and supported message backup formats. Track source provenance, missing bytes, confidence and original metadata. Never execute recovered applications or macros. All exports require physical destination isolation. Current status: architecture only, no device acquisition or backup parser implemented.
