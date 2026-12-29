> [!NOTE]
> Coming from 0.3? Install 0.4 over it: iOS, your apps and settings stay. The first start of iOS can take a few minutes longer.

This is the version that makes Androi work on more phones. Most of it began with your reports. Thank you!

### New

- **Animated wallpapers.** *Settings › Wallpapers* searches, downloads and applies `.tendies` wallpapers, with previews, on iOS 18.7.2 and iOS 27.3. *Import tendies* takes a file of your own.
- **A GPU driver for Mali phones.** Androi brings PanVK, so phones like the Helio G99 can draw iOS with the GPU (#9, asked for by @Cryztalic).
- **Sileo and tweak support on iOS 27.3.** Before, they were for iOS 18 only.
- **Camera with the CPU renderer**, on phones whose GPU driver can be used for it (#18, asked for by @easyvpn848-star).
- **Raise the home bar** (*Settings*): iOS ends a little above the bottom, clear of Android's own swipe up. On by default on Samsung phones (#13, asked for by @omasianwhite-droid).
- The start page offers the iOS version that is not installed yet, with its own download.

### Fixed: iOS did not start

- iOS 27.3 stopped with exit code 132 on processors without newer instructions, such as the Snapdragon 6 Gen 3 (#7, thanks @stanleykan22-hash).
- iOS 27.3 stopped on phones without pointer authentication (#14, thanks @Aamiirr).
- Androi stopped with exit code 134 on Android 12 and older, before iOS began (#12, thanks @Kyot4ro).
- Import IPSW refused a good file because of its name. It goes by the file's size now (#2, thanks @killuaxiaomi-lang).
- An iOS that 0.3 prepared wrongly is found and prepared again.

### Fixed: while iOS runs

- Safari loaded forever on older processors, because the process that draws pages crashed (#6, thanks @Kauanzinho208).
- The picture froze after the screen was locked and unlocked a few times.
- The flashlight turned the screen pink on Mali phones.
- With the Turnip driver, the Dynamic Island flickered, labels had boxes behind them and shapes lost parts.
- With PanVK, icons and labels lost their middle or had the wrong colors.
- iOS could stand still while it waited for the GPU.
- The back swipe from the side edges stays inside iOS (#9, thanks @Cryztalic).

### Faster

- Touches and pictures take a shorter way through Androi's kernel.
- iOS and the GPU share memory instead of sending messages for every call.
- Faster shaders and lighter drawing, from iDroid's newest GPU work.
- The screen has the fast cores. Background work stays on the slower ones, also on phones that do not let apps choose, like many with a Helio G99.
- iOS 27.3: widgets and wallpapers get enough time to appear. Before, iOS ended them and began again, many times.

On a Poco F7, iOS 27.3 went from about 39 to 55 frames a second between two test builds of 0.4. The last changes came after that and are not measured yet.

### Phones used by testers

| Phone | Chip |
| --- | --- |
| Poco F7 | Snapdragon 8s Gen 4 |
| Redmi Note 9 Pro | Snapdragon 720G |
| Infinix Note 30 4G | Helio G99 |
| Samsung Galaxy A24 | Helio G99 |
| Redmi Note 14 4G | Helio G99 Ultra |
| Tecno Pova 6 | Helio G99 Ultimate |
| Samsung Galaxy A36 5G | Snapdragon 6 Gen 3 |

Your phone is not here? It may still work: see if the checks on the setup page pass.

### Known issues

- **Helio G99:** iOS runs, but slowly with the GPU. If the CPU renderer is faster on your phone, use *Settings › Renderer › CPU*. Safari's pages stay white there.
- **Snapdragon 6 Gen 3 (Adreno 710):** there can be black blocks on the screen. This version has a change for it that is not confirmed yet.
- **Moto G54 and other PowerVR phones:** the CPU draws iOS, so Safari and the camera do not work. Planned for 0.5.
- **iOS 27.3** needs more of the phone than iOS 18.7.2, and its first minutes are slower. *Settings › Rendering quality › 2× · no liquid glass* helps.
- iOS 27.3: videos recorded with the camera have problems with the microphone. Planned for 0.5.
- Swiping up at the very bottom can leave Androi, because Android keeps that gesture (#9). *Raise the home bar* helps.
- The App Store says "Cannot Connect" (#3). Apple Account, iCloud, iMessage and FaceTime cannot sign in.
- Import IPA only takes apps that are not encrypted.
- Passcode and Face ID cannot be turned on. No Bluetooth, calls or SMS in iOS.

### Next: 0.5

iPadOS for tablets, more iOS versions, PowerVR phones, and video with sound on iOS 27.

### Thanks

For reports, logs and ideas on GitHub:

- @killuaxiaomi-lang: Import IPSW refused a good file (#2)
- @Kauanzinho208: Safari on the Moto G54 and G84, with logs of both (#6)
- @stanleykan22-hash: exit code 132 on iOS 27.3 (#7)
- @Cryztalic: PanVK for the Helio G99, and the gestures (#9)
- @Kyot4ro: logs from Android 12 (#12)
- @omasianwhite-droid: a test and the home bar (#13)
- @Aamiirr: iOS 27.3 on the Poco X3 Pro (#14)
- @easyvpn848-star: four reports about the Tecno Pova 6 (#15, #16, #17, #18)
- @hydrexe and @orreip-cmd: Safari's internet and the App Store (#1, #3)

And everyone in the Telegram group who installed one test build after another and sent logs.

Androi builds on the work of others: [iDroid](https://github.com/tiann/iDroid), whose GPU path and many findings are in here, Mesa (Turnip and PanVK), ElleKit and Sileo. The wallpapers come from the users of [cowabun.ga](https://cowabun.ga).

### Install

Download **Androi.apk** below and open it. Steps and requirements are in the [README](https://github.com/RanPray/Androi#readme).

**Full changelog**: https://github.com/RanPray/Androi/compare/v0.3...v0.4
