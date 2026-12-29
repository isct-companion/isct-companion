import type { OtpImportAccount } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { invoke } from '@app/api/native-error'

export type { OtpImportAccount }
export const importOtp = (payload: string): Promise<OtpImportAccount[]> =>
  invoke('import_school_otp', { payload })
export const readOtpImage = async (file: File): Promise<string> => {
  if (file.size > 10 * 1024 * 1024) throw new Error(t('otpImport.chooseAQRCodeImage'))
  const { BrowserQRCodeReader } = await import('@zxing/browser')
  const url = URL.createObjectURL(file)
  try {
    return (await new BrowserQRCodeReader().decodeFromImageUrl(url)).getText()
  } catch {
    throw new Error(t('settings.otp.noQRCodeFoundChoose'))
  } finally {
    URL.revokeObjectURL(url)
  }
}
