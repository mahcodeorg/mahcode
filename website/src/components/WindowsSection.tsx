import { AppWindow } from 'lucide-react';
import { INSTALL_COMMAND } from '../content/downloadLinks';
import { CopyText } from './CopyText';
import { Icon } from './Icon';

export function WindowsSection() {
  return (
    <section id="windows" className="with-icon">
      <Icon of={AppWindow} size={36} />
      <h2>Windows, through WSL</h2>
      <p>
        There is no Windows app. mahcode runs inside WSL, the Linux that comes with Windows, and you
        use it in your Windows browser. We haven't tested this on Windows yet, so tell us where it
        squeaks.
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
