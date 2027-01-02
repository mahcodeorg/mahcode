import { AppWindow, Download } from 'lucide-react';
import { INSTALL_COMMAND, WINDOWS_INSTALL_COMMAND } from '../content/downloadLinks';
import { useRelease } from '../lib/latestRelease';
import { CopyText } from './CopyText';
import { Icon } from './Icon';

/** PowerShell install and zip archive when available, plus WSL instructions. */
export function WindowsSection() {
  const zip = useRelease()?.windowsZip;
  return (
    <section id="windows" className="with-icon">
      <Icon of={AppWindow} size={36} />
      <h2>Windows</h2>
      <p>
        Windows 10 and 11, 64-bit Intel or AMD. Install the background service and terminal app
        from PowerShell:
      </p>
      <CopyText text={WINDOWS_INSTALL_COMMAND} command />
      {zip && (
        <div>
          <a className="download__button download__button--yours" href={zip}>
            <Icon of={Download} size={20} />
            Download Windows zip
          </a>
        </div>
      )}
      <ol className="steps">
        <li>
          <p>
            Start the background service with <code>mahcode serve</code> and keep that window open.
          </p>
        </li>
        <li>
          <p>
            In a second window, run <code>mahcode tui</code> (or connect from a phone or Mac through
            a relay).
          </p>
        </li>
      </ol>
      <p>
        There is no Windows desktop app, Start menu entry, or autostart yet, and personal bots with
        the folder lock don't work on Windows yet.
      </p>
      <h3>Or through WSL</h3>
      <p>
        You can also run mahcode inside WSL, the Linux that comes with Windows. We haven't tested
        this on Windows yet, so tell us where it squeaks.
      </p>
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
          <p>In Ubuntu, install mahcode:</p>
          <CopyText text={INSTALL_COMMAND} command />
        </li>
        <li>
          <p>
            Run <code>mahcode tui</code> in Ubuntu, or connect from a phone or Mac through a relay.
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
