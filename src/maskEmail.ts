// "name@example.com" -> "n***@example.com" (same idea as the log redaction).
export function maskEmail(email: string): string {
  const at = email.indexOf("@");
  if (at <= 0) return "***";
  return `${email[0]}***${email.slice(at)}`;
}