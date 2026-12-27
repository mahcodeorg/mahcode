import { AppWindow, ChevronDown, Laptop, SquareTerminal } from 'lucide-react';
import { useState } from 'react';
import { Link } from 'react-router-dom';
import { DOWNLOAD_LINKS } from '../content/downloadLinks';
import { detectVisitor, type System } from '../lib/detectSystem';
import { Icon } from './Icon';
import { LinuxChooser } from './LinuxChooser';

const SYSTEMS: readonly System[] = ['mac', 'windows', 'linux'];

/** The three ways in, with the visitor's own system first and in copper. */
export function DownloadChoices() {
  // Read before the first paint, so nothing moves afterwards.
  const [detected] = useState(detectVisitor);
  const [linuxOpen, setLinuxOpen] = useState(false);
  const order = [...SYSTEMS].sort((a, b) => Number(b === detected.system) - Number(a === detected.system));
  const look = (system: System) =>
    system === detected.system ? 'download__button download__button--yours' : 'download__button';

  const buttons = {
    mac: (
      <a key="mac" className={look('mac')} href={DOWNLOAD_LINKS.macDmgUrl}>
        <Icon of={Laptop} size={20} />
        Download for Mac
      </a>
    ),
    windows: (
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
      <p className="download__note">
        The Mac download is for Apple Silicon, macOS 13 or later, and holds only the app. The install
        command gets you mahcode and the app in one go.
      </p>
      <div id="linux-chooser" hidden={!linuxOpen}>
        <LinuxChooser detected={detected.distro} />
      </div>
    </div>
  );
}
