import { AppWindow, ChevronDown, Laptop, SquareTerminal } from 'lucide-react';
import { useState } from 'react';
import { Link } from 'react-router-dom';
import { DOWNLOAD_LINKS, INSTALL_COMMAND } from '../content/downloadLinks';
import { detectVisitor, type System } from '../lib/detectSystem';
import { useRelease } from '../lib/latestRelease';
import { CopyText } from './CopyText';
import { Icon } from './Icon';
import { LinuxChooser } from './LinuxChooser';

const SYSTEMS: readonly System[] = ['mac', 'windows', 'linux'];

/**
 * The three ways in, with the visitor's own system first and in copper.
 * `withCommand` adds the plain install command under them.
 */
export function DownloadChoices({ withCommand = false }: { withCommand?: boolean }) {
  // Read before the first paint, so nothing moves afterwards.
  const [detected] = useState(detectVisitor);
  const [linuxOpen, setLinuxOpen] = useState(false);
  const release = useRelease();
  const windowsSetup = release?.windowsSetup;
  const forMac = detected.system === 'mac' || detected.system === null;
  // The open Linux choice has the command already. A Mac visitor keeps this one,
  // because the note above points at it.
  const commandBelow = !linuxOpen || detected.system === 'mac';
  const order = [...SYSTEMS].sort((a, b) => Number(b === detected.system) - Number(a === detected.system));
  const look = (system: System) =>
    system === detected.system ? 'download__button download__button--yours' : 'download__button';

  const buttons = {
    mac: (
      <a key="mac" className={look('mac')} href={release?.macDmg ?? DOWNLOAD_LINKS.latestReleaseUrl}>
        <Icon of={Laptop} size={20} />
        Download for Mac
        {!forMac && <small>Apple Silicon</small>}
      </a>
    ),
    windows: windowsSetup ? (
      <a key="windows" className={look('windows')} href={windowsSetup}>
        <Icon of={AppWindow} size={20} />
        Download for Windows
        {detected.system !== 'windows' && <small>64-bit</small>}
      </a>
    ) : (
      <Link key="windows" className={look('windows')} to="/install#windows">
        <Icon of={AppWindow} size={20} />
        Windows (WSL)
      </Link>
    ),
    linux: (
      <button
        key="linux"
        type="button"
        className={look('linux')}
        aria-expanded={linuxOpen}
        aria-controls="linux-chooser"
        onClick={() => setLinuxOpen((open) => !open)}
      >
        <Icon of={SquareTerminal} size={20} />
        Download for Linux
        <Icon of={ChevronDown} size={18} />
      </button>
    ),
  };

  return (
    <div className="download">
      <div className="download__buttons">{order.map((system) => buttons[system])}</div>
      {forMac && (
        <p className="download__note">
          The Mac app is for Apple Silicon and macOS 13 or later. It is only the app: mahcode itself
          comes with the command below, and that brings the app too.
        </p>
      )}
      {windowsSetup && detected.system === 'windows' && (
        <p className="download__note">
          For Windows 10 or 11, 64-bit. The file is not signed, so Windows shows "Windows protected
          your PC". Choose More info, then Run anyway.{' '}
          <Link to="/install#windows">More about Windows</Link>
        </p>
      )}
      <div id="linux-chooser" hidden={!linuxOpen}>
        <LinuxChooser detected={detected.distro} />
      </div>
      {withCommand && (
        <div className="download__command">
          {commandBelow && (
            <>
              <p>Or run this in a terminal on Linux or a Mac:</p>
              <CopyText text={INSTALL_COMMAND} command />
            </>
          )}
          <Link to="/install">Other ways to install</Link>
        </div>
      )}
    </div>
  );
}
