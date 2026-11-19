import { QrCode } from 'lucide-react';
import { useState } from 'react';
import { currentPlatform } from '../../lib/platform';
import { isNativePlatform } from '../../store/platformVault';
import { Button, Spinner } from '../ui/primitives';

/**
 * "Scan QR" via ML Kit: the Google code scanner on Android, the plugin's
 * camera view on iOS. Native only: the plain web build renders nothing and
 * offers "Paste pairing link" instead.
 */
export function QrScanButton({ onScan, onError }: { onScan: (text: string) => void; onError: (message: string) => void }) {
  const [busy, setBusy] = useState(false);
  if (!isNativePlatform()) return null;

  const scan = async () => {
    setBusy(true);
    try {
      const { BarcodeScanner, BarcodeFormat } = await import('@capacitor-mlkit/barcode-scanning');
      const { supported } = await BarcodeScanner.isSupported();
      if (!supported) {
        onError('QR scanning is not supported on this device. Paste the pairing link instead.');
        return;
      }
      if (currentPlatform() === 'ios') {
        const { camera } = await BarcodeScanner.requestPermissions();
        if (camera !== 'granted' && camera !== 'limited') {
          onError('Camera access is off. Allow it in Settings → mahcode, or paste the pairing link instead.');
          return;
        }
      } else {
        // The Google code scanner module ships through Play services (Android only).
        const { available } = await BarcodeScanner.isGoogleBarcodeScannerModuleAvailable();
        if (!available) {
          await BarcodeScanner.installGoogleBarcodeScannerModule();
          onError('Installing the QR scanner from Google Play services. Try again in a moment.');
          return;
        }
      }
      const { barcodes } = await BarcodeScanner.scan({ formats: [BarcodeFormat.QrCode] });
      const value = barcodes[0]?.rawValue;
      if (value) onScan(value);
    } catch (error) {
      const message = (error as Error).message || '';
      // Closing the scanner without a result is not an error worth showing.
      if (!/cancel/i.test(message)) onError(`Could not scan: ${message || 'unknown error'}`);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Button variant="secondary" className="w-full" onClick={() => void scan()} disabled={busy}>
      {busy ? <Spinner /> : <QrCode className="h-4 w-4" />} Scan QR code
    </Button>
  );
}
