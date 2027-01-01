**PS5 Slim: rest mode.** Off by default, and experimental. To turn it on: `sudo psbootctl config set S3_RESUME_ENABLED=1`, then restart. The OS can then suspend, the DualSense's PS button wakes the PS5, and the pad connects again with its input. To turn it off: `sudo psbootctl config unset S3_RESUME_ENABLED`. Tried on a Slim only, not on the first PS5 or the Pro.

**The PS5 payload's page.** X is to press the item picked with the arrows, not what the pointer happens to rest on. Still wrong on a PS5: the pointer stays on the screen, and O goes back two steps at once.

A Mac gets nothing new but the version.

Machines on a kernel bundle take it with their next OS image, or by `sudo systemctl start psboot-kernel-update.service`, then a restart. From before 0.2.0-pre.4, see [its notes](https://github.com/psboot-dev/psboot/releases/tag/v0.2.0-pre.4) first.

The bundles of a distribution's own kernel (`latest-fedora-45`, `latest-debian-13` and so on) still have the kernel before this one: leave rest mode off on them until they are built again.
