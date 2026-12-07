# Installing Job Search Assistant

You need one file: the installer for your computer. Nothing else has to be installed first.

This app is new and not yet "signed" (registered with Apple or Microsoft, which costs money).
Because of that, your computer will warn you the first time. The steps below show exactly what
to click. You only do this once.

## On a Mac

Works on Macs with Apple chips (M1 or newer) running macOS 13 Ventura or later.

1. Double-click the file `JobSearchAssistant-...-macos-arm64.dmg`. A window opens.
2. Drag **Job Search Assistant** onto the **Applications** folder in that window.
3. Open your **Applications** folder and double-click **Job Search Assistant**.
4. A message says Apple could not check the app. Click **Done** (not "Move to Trash").
5. Open **System Settings**, click **Privacy & Security** in the sidebar, and scroll down.
   Next to "Job Search Assistant was blocked", click **Open Anyway**.
6. Enter your Mac password if asked, then click **Open Anyway** once more.

From then on it opens like any other app. You can eject the "Job Search Assistant" disk in Finder
and delete the `.dmg` file.

## On Windows

Works on Windows 10 and 11 (64-bit, not ARM). You do not need an administrator account.

1. Download `JobSearchAssistant-Setup-...-windows-x64.exe`. If your browser says the file
   "isn't commonly downloaded", choose **Keep** (in Edge: click **...** then **Keep**, then
   **Show more** and **Keep anyway**).
2. Double-click the file.
3. A blue box says "Windows protected your PC". Click **More info**, then **Run anyway**.
4. The installer finishes by itself and opens the app. Next time, find it in the Start menu
   under **Job Search Assistant**.

**If Windows says it blocked the app and there is no "Run anyway":** your PC has
**Smart App Control** turned on. It refuses every app that is not signed, and this one cannot be
installed there until it is signed. Please tell the person who sent you the app. (Turning Smart
App Control off is possible, but Windows does not let you turn it back on without resetting the PC,
so we do not ask you to.)

## Updating

A new version comes as a new installer. Install it the same way: on a Mac drag it to
Applications and choose **Replace**; on Windows run the new installer. Your profile, CV and
job list are kept.

## Removing it

- **Mac:** drag **Job Search Assistant** from Applications to the Bin.
- **Windows:** Settings > Apps > Installed apps, find **Job Search Assistant**, click **...** and
  **Uninstall**.

Your files stay on the computer after removal, in case you reinstall: your CV, letters and job
list are in the **Job Search Assistant** folder in your home folder (on Windows, `C:\Users\<your name>`).
The app's own settings and sign-in are in a folder named `JobSearchAssistant`, in
`~/Library/Application Support` on a Mac and in `%APPDATA%` on Windows (paste `%APPDATA%` into the
File Explorer address bar). Delete both folders to remove everything.
