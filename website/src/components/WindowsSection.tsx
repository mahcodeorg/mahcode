import { AppWindow, Download } from 'lucide-react';
import { INSTALL_COMMAND } from '../content/downloadLinks';
import { useRelease } from '../lib/latestRelease';
import { CopyText } from './CopyText';
import { Icon } from './Icon';

/** The setup file when the latest release has one, else WSL alone. */
export function WindowsSection() {
  const setup = useRelease()?.windowsSetup;
  return (
    <section id="windows" className="with-icon">
      <Icon of={AppWindow} size={36} />
      {setup ? (
        <>
          <h2>Windows</h2>
          <p>
            A setup file for Windows 10 and 11, 64-bit Intel or AMD. No administrator rights or
            terminal needed.
          </p>
          <div>
            <a className="download__button download__button--yours" href={setup}>
              <Icon of={Download} size={20} />
              Download for Windows
            </a>
          </div>
          <ol className="steps">
            <li>
              <p>
                Open the file. It is not signed, so Windows shows "Windows protected your PC". Choose
                More info, then Run anyway.
              </p>
            </li>
            <li>
              <p>Click through the setup. At the end it offers to start mahcode.</p>
            </li>
            <li>
              <p>
                Later, start mahcode from the Start menu. It opens in its own window, and it keeps
                running when you close that. Stop mahcode, also in the Start menu, shuts it down.
              </p>
            </li>
          </ol>
          <p>
            Connect in mahcode installs Claude Code, Codex or Antigravity and opens the sign-in. Codex
            needs Node.js for this. You can also use API keys.
          </p>
          <p>
            To upgrade, run the newer setup file. On Windows, mahcode doesn't start by itself when you
            sign in, and personal bots with the folder lock don't work yet.
          </p>
          <h3>Or through WSL</h3>
          <p>
            You can also run mahcode inside WSL, the Linux that comes with Windows, and use it in your
            Windows browser. We haven't tested this on Windows yet, so tell us where it squeaks.
          </p>
        </>
      ) : (
        <>
          <h2>Windows, through WSL</h2>
          <p>
            There is no Windows app. mahcode runs inside WSL, the Linux that comes with Windows, and
            you use it in your Windows browser. We haven't tested this on Windows yet, so tell us
            where it squeaks.
          </p>
        </>
      )}
      <ol className="steps">
        <li>
          <p>In PowerShell, run as administrator, then restart. You get Ubuntu.</p>
          <CopyText text="wsl --install" command />
        </li>
        <li>
          <p>
            Open Ubuntu and make sure systemd is on. If this command prints a list of settings, it
            is.
          </p>
          <CopyText text="systemctl --user show-environment" command />
          <p>
            If it prints an error, add these two lines to <code>/etc/wsl.conf</code> (with{' '}
            <code>sudo nano /etc/wsl.conf</code>):
          </p>
          <pre>{'[boot]\nsystemd=true'}</pre>
          <p>Then run this in PowerShell and open Ubuntu again.</p>
          <CopyText text="wsl --shutdown" command />
        </li>
        <li>
          <p>In Ubuntu, install mahcode. If it mentions WebKitGTK, you can skip that.</p>
          <CopyText text={INSTALL_COMMAND} command />
        </li>
        <li>
          <p>
            In your Windows browser, open <a href="http://localhost:4040">http://localhost:4040</a>.
          </p>
        </li>
      </ol>
      <p>
        Claude Code, Codex or Antigravity have to be installed and logged in inside Ubuntu too, or
        use API keys. Windows may put WSL to sleep after you close its last window, and your bots
        with it.
      </p>
    </section>
  );
}
