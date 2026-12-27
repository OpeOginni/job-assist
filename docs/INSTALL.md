# Installing J*b Assist

Choose your computer under [All downloads](https://assist.opeoginni.dev/#download).
The installer comes directly from [GitHub Releases](https://github.com/OpeOginni/job-assist/releases/latest).

This app is new and not yet "signed" (registered with Apple or Microsoft, which costs money).
Because of that, your computer will warn you when you install it, and again for each new version.
The steps below show exactly what to click.

## On a Mac

Works on Macs with Apple chips (M1 or newer) running macOS 13 Ventura or later, and on Intel Macs
running macOS 12 Monterey or later.

1. Double-click the installer ending in `macos-arm64.dmg` for Apple chips, or
   `macos-x64.dmg` for Intel. A window opens.
2. Drag **J*b Assist** onto the **Applications** folder in that window.
3. Open your **Applications** folder and double-click **J*b Assist**.
4. A message says Apple could not check the app. Click **Done** (on macOS 13 and 14: **Cancel**),
   not "Move to Trash".
5. Open **System Settings**, click **Privacy & Security** in the sidebar, and scroll down (on
   macOS 12: **System Preferences**, then **Security & Privacy**).
   Next to the message that "J*b Assist" (or "Jb Assist") was blocked, click **Open Anyway**.
6. Enter your Mac password if asked, then click **Open Anyway** once more (on macOS 13 and 14 the
   button is called **Open**).

From then on it opens like any other app. You can eject the "Jb Assist" disk in Finder
and delete the `.dmg` file.

## On Windows

Works on Windows 10 and 11 (64-bit, not ARM). You do not need an administrator account.

1. Download the file ending in `windows-x64.exe`. If your browser says the file
   "isn't commonly downloaded", choose **Keep** (in Edge: click **...** then **Keep**, then
   **Show more** and **Keep anyway**).
2. Double-click the file.
3. A blue box says "Windows protected your PC". Click **More info**, then **Run anyway**.
4. The installer copies the app, then shows a last page with **Open J*b Assist** ticked. Click
   **Finish** and the app opens. Next time, find it in the Start menu under **Jb Assist**.

**If Windows says it blocked the app and there is no "Run anyway":** your PC has
**Smart App Control** turned on. It refuses every app that is not signed, and this one cannot be
installed there until it is signed. Please let us know on the app's issues page,
https://github.com/OpeOginni/job-assist/issues. (Turning Smart
App Control off is possible, but Windows does not let you turn it back on without resetting the PC,
so we do not ask you to.)

## Updating

A new version comes as a new installer. Do not remove the old one first. Your profile, CV, job list,
AI account and Chrome connection are kept.

- **Windows:** run the new installer. It closes the app, replaces it and offers to open it again. If
  the blue box shows, click **More info**, then **Run anyway**.
- **Mac:** quit the app, open the new `.dmg`, drag **J*b Assist** to **Applications** and choose
  **Replace**. If it is blocked when you open it, follow steps 4 to 6 above again.

### Keep a copy first

A new version may upgrade the app's own files, and an older version may not be able to open them
afterwards. Before you update, quit the app and copy these two folders somewhere safe:

- **Jb Assist** in your home folder: your CV, letters and job list. On older installations this
  folder may be called **Job Search Assistant**. Use **Profile > Open my folder** to check before quitting.
- **JobSearchAssistant**: the app's settings, sign-in and conversations.
  - **Mac:** in Finder, choose **Go > Go to Folder** and enter `~/Library/Application Support`.
  - **Windows:** paste `%APPDATA%` into the File Explorer address bar.

The **JobSearchAssistant** folder also holds your sign-ins (your AI account, and on a Mac your job
site passwords with the key that opens them), so keep the copy somewhere private.

To go back, quit the app, install the older version, and put both copies back in place of the
folders that are there.

## Removing it

- **Mac:** drag **J*b Assist** from Applications to the Bin.
- **Windows:** Settings > Apps > Installed apps, find **J*b Assist**, click **...** and
  **Uninstall**.

Your files stay on the computer after removal, in case you reinstall: your CV, letters and job
list are in the **Jb Assist** folder in your home folder (on Windows, `C:\Users\<your name>`).
The app's own settings and sign-in are in a folder named `JobSearchAssistant`, in
`~/Library/Application Support` on a Mac and in `%APPDATA%` on Windows (paste `%APPDATA%` into the
File Explorer address bar). Delete both folders to remove everything.

The browser helper keeps its connection to your browser in folders named `browse` inside the hidden
folders `.config`, `.local/share`, `.local/state` and `.cache` in your home folder. If no other app
uses it, delete those four `browse` folders and remove the browse extension from Chrome.
