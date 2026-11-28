import { DOWNLOAD_LINKS } from './downloadLinks';

export interface LegalPlaceholders {
  developerLegalName: string;
  contactEmail: string;
  developerAddress: string;
  governingLawJurisdiction: string;
  effectiveDate: string;
  appName: string;
  bundleId: string;
  repositoryUrl: string;
}

/**
 * Fill these placeholders before submitting the iOS or macOS builds
 * to App Store Connect. Every legal page reads from this single object.
 */
export const LEGAL_CONFIG: LegalPlaceholders = {
  developerLegalName: '[Developer legal name]',
  contactEmail: '[Contact email]',
  developerAddress: '[Developer physical address]',
  governingLawJurisdiction: '[Governing-law jurisdiction]',
  effectiveDate: '[Effective date]',
  appName: 'mahcode',
  bundleId: 'dev.mahcode.app',
  repositoryUrl: DOWNLOAD_LINKS.repoUrl,
};

export interface LegalSection {
  id: string;
  heading: string;
  paragraphs: string[];
  bullets?: string[];
}

export function buildEulaSections(cfg: LegalPlaceholders): LegalSection[] {
  return [
    {
      id: 'acknowledgement',
      heading: '1. Acknowledgement and Contracting Parties',
      paragraphs: [
        `This End User License Agreement ("EULA") is a legal agreement between you ("End-User" or "you") and ${cfg.developerLegalName} ("Developer", "we", or "us") governing your use of the ${cfg.appName} mobile and desktop client applications (${cfg.bundleId}) and any related documentation (collectively, the "Licensed Application").`,
        'You and Developer acknowledge that this EULA is concluded between you and Developer only, and not with Apple Inc. ("Apple"). Developer, not Apple, is solely responsible for the Licensed Application and its content. This EULA does not provide usage rules that conflict with the Apple Media Services Terms and Conditions as of the Effective Date.',
      ],
    },
    {
      id: 'scope-of-license',
      heading: '2. Scope of License',
      paragraphs: [
        `Developer grants you a non-transferable, non-exclusive, revocable license to install and use the Licensed Application on any Apple-branded products that you own or control, solely as permitted by the Usage Rules set forth in the Apple Media Services Terms and Conditions, except that the Licensed Application may also be accessed and used by other accounts associated with you via Family Sharing or volume purchasing.`,
        'The Licensed Application is a client interface designed to connect to a self-hosted mahcode daemon running on hardware you own or control (directly or via a self-hosted mahcode relay). The underlying open-source daemon, CLI, and workspace crates are licensed separately under the MIT OR Apache-2.0 licenses in the source repository.',
      ],
    },
    {
      id: 'self-hosted-and-ai-responsibility',
      heading: '3. Self-Hosted Daemon and AI Agent Responsibility',
      paragraphs: [
        'The Licensed Application connects to a mahcode daemon that you operate. When you send prompts or approve tool calls through the Licensed Application, the daemon executes file edits, shell commands, subagent turns, browser actions, and scheduled automations on your host machine using your configured credentials.',
      ],
      bullets: [
        'You are solely responsible for securing your daemon host, API tokens (MAHCODE_API_TOKEN), relay enrollment tokens, and paired devices.',
        'You are solely responsible for reviewing and supervising commands, code changes, and tool executions initiated by AI models or external agent engines connected to your daemon.',
        'You must comply with the acceptable use policies, rate limits, and terms of service of any third-party AI model providers or subscriptions you configure (including Anthropic, OpenAI, Google Gemini, OpenRouter, or ChatGPT subscription flows).',
      ],
    },
    {
      id: 'maintenance-and-support',
      heading: '4. Maintenance and Support',
      paragraphs: [
        `Developer is solely responsible for providing any maintenance and support services with respect to the Licensed Application, as specified in this EULA or as required under applicable law. You and Developer acknowledge that Apple has no obligation whatsoever to furnish any maintenance and support services with respect to the Licensed Application.`,
        `Support inquiries and bug reports may be directed to ${cfg.contactEmail} or via ${cfg.repositoryUrl}.`,
      ],
    },
    {
      id: 'warranty',
      heading: '5. Warranty and Apple Refund Role',
      paragraphs: [
        'THE LICENSED APPLICATION IS PROVIDED "AS IS" AND "AS AVAILABLE", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE, AND NON-INFRINGEMENT.',
        'Developer is solely responsible for any product warranties, whether express or implied by law, to the extent not effectively disclaimed. In the event of any failure of the Licensed Application to conform to any applicable warranty, you may notify Apple, and Apple will refund the purchase price (if any) for the Licensed Application to you. To the maximum extent permitted by applicable law, Apple will have no other warranty obligation whatsoever with respect to the Licensed Application, and any other claims, losses, liabilities, damages, costs, or expenses attributable to any failure to conform to any warranty will be Developer’s sole responsibility.',
      ],
    },
    {
      id: 'product-claims',
      heading: '6. Product Claims',
      paragraphs: [
        'You and Developer acknowledge that Developer, not Apple, is responsible for addressing any claims by you or any third party relating to the Licensed Application or your possession and/or use of the Licensed Application, including, but not limited to:',
      ],
      bullets: [
        'Product liability claims;',
        'Any claim that the Licensed Application fails to conform to any applicable legal or regulatory requirement; and',
        'Claims arising under consumer protection, privacy, or similar legislation, including in connection with the Licensed Application’s use of platform frameworks.',
      ],
    },
    {
      id: 'intellectual-property',
      heading: '7. Intellectual Property Rights',
      paragraphs: [
        'You and Developer acknowledge that, in the event of any third-party claim that the Licensed Application or your possession and use of the Licensed Application infringes that third party’s intellectual property rights, Developer, not Apple, will be solely responsible for the investigation, defense, settlement, and discharge of any such intellectual property infringement claim.',
      ],
    },
    {
      id: 'legal-compliance',
      heading: '8. Legal Compliance and Export Control',
      paragraphs: [
        'You represent and warrant that (i) you are not located in a country that is subject to a U.S. Government embargo, or that has been designated by the U.S. Government as a "terrorist supporting" country; and (ii) you are not listed on any U.S. Government list of prohibited or restricted parties.',
      ],
    },
    {
      id: 'third-party-terms',
      heading: '9. Third-Party Terms of Agreement',
      paragraphs: [
        'You must comply with all applicable third-party terms of agreement when using the Licensed Application, including your wireless data service agreement, cloud hosting terms for your daemon or relay, and the terms of any AI model provider or MCP server you connect.',
      ],
    },
    {
      id: 'third-party-beneficiary',
      heading: '10. Third-Party Beneficiary',
      paragraphs: [
        'You and Developer acknowledge and agree that Apple, and Apple’s subsidiaries, are third-party beneficiaries of this EULA, and that, upon your acceptance of the terms and conditions of this EULA, Apple will have the right (and will be deemed to have accepted the right) to enforce this EULA against you as a third-party beneficiary thereof.',
      ],
    },
    {
      id: 'limitation-of-liability',
      heading: '11. Limitation of Liability',
      paragraphs: [
        `TO THE MAXIMUM EXTENT PERMITTED BY APPLICABLE LAW, IN NO EVENT SHALL ${cfg.developerLegalName.toUpperCase()} BE LIABLE FOR ANY INDIRECT, INCIDENTAL, SPECIAL, CONSEQUENTIAL, OR PUNITIVE DAMAGES, OR ANY LOSS OF DATA, CODE, PROFITS, OR REVENUE ARISING OUT OF OR RELATED TO YOUR USE OF THE LICENSED APPLICATION OR ANY COMMANDS EXECUTED BY YOUR SELF-HOSTED DAEMON.`,
      ],
    },
    {
      id: 'termination-and-governing-law',
      heading: '12. Termination and Governing Law',
      paragraphs: [
        'This EULA is effective until terminated by you or Developer. Your rights under this EULA will terminate automatically without notice if you fail to comply with any of its terms. Upon termination, you must cease all use of the Licensed Application and delete all copies from your devices.',
        `This EULA is governed by and construed in accordance with the laws of ${cfg.governingLawJurisdiction}, without regard to its conflict of law principles.`,
      ],
    },
    {
      id: 'contact',
      heading: '13. Developer Contact Information',
      paragraphs: [
        `Questions, complaints, or claims with respect to the Licensed Application should be directed to: ${cfg.developerLegalName}, ${cfg.developerAddress}, Email: ${cfg.contactEmail}.`,
      ],
    },
  ];
}

export function buildPrivacySections(cfg: LegalPlaceholders): LegalSection[] {
  return [
    {
      id: 'overview',
      heading: '1. Architecture and Data Flow',
      paragraphs: [
        `${cfg.appName} (${cfg.bundleId}) is a client application for a self-hosted mahcode daemon. It does not require a vendor cloud account, and ${cfg.developerLegalName} does not operate a central data-collection backend for your sessions, prompts, or source code.`,
        'When you use the app, it communicates directly with the daemon URL you configure (for example, your local machine, private network, or Kubernetes ingress) or through a mahcode relay server you or your organization operate.',
      ],
    },
    {
      id: 'what-stays-on-device',
      heading: '2. Data Stored on Your Device',
      paragraphs: [
        'The client stores only the configuration needed to reconnect to your daemons:',
      ],
      bullets: [
        'Server entries (display name, daemon or relay URL, and last selected model preference) stored locally on the device.',
        'Authentication tokens, pairing keys, and relay client credentials stored in the platform secure enclave: iOS/macOS Keychain (via Keychain services / Capacitor Secure Storage) and Android Keystore (AES-GCM encrypted).',
        'On standard web browsers, tokens are kept in sessionStorage by default unless you explicitly enable "Remember token on this device".',
      ],
    },
    {
      id: 'relay-encryption',
      heading: '3. Remote Access Relay and End-to-End Encryption',
      paragraphs: [
        'When you connect to a daemon through a mahcode relay, client-to-daemon traffic is end-to-end encrypted using Noise_IK_25519_ChaChaPoly_BLAKE2s inside the WebSocket tunnel.',
        'The relay only forwards opaque encrypted bytes and sees connection metadata (machine IDs, client IP addresses for rate-limiting, token IDs, packet timing, and sizes). It stores only hashes of machine secrets and client tokens and cannot read your prompts, transcripts, or code. LLM provider traffic flows directly from your daemon to your configured provider and never crosses the relay.',
      ],
    },
    {
      id: 'camera-and-permissions',
      heading: '4. Device Permissions',
      paragraphs: [
        'The iOS and Android apps request camera access solely when you choose to scan a QR code during relay device pairing (mc relay pair). Camera frames are processed locally on-device to decode the mahcode://pair link and are never uploaded or stored.',
      ],
    },
    {
      id: 'analytics-and-tracking',
      heading: '5. No Analytics or Third-Party Tracking',
      paragraphs: [
        `${cfg.appName} contains no third-party advertising SDKs, no behavioral analytics, and no crash-telemetry collectors operated by ${cfg.developerLegalName}.`,
        'Note that prompts you send to your daemon are forwarded by your daemon to whichever AI model providers you configure (such as Anthropic, OpenAI, Google Gemini, or OpenRouter), which process those requests under their own privacy policies.',
      ],
    },
    {
      id: 'deletion-and-contact',
      heading: '6. Deleting Data and Contact',
      paragraphs: [
        'You can remove stored servers and Keychain/Keystore credentials at any time from the app’s server settings, revoke a paired device from your daemon using `mc relay revoke <device>`, or uninstall the application.',
        `For privacy questions, contact ${cfg.developerLegalName} at ${cfg.contactEmail} (${cfg.developerAddress}).`,
      ],
    },
  ];
}
