param([string]$Fixture)
$ErrorActionPreference='Stop'
$dir=(Resolve-Path -LiteralPath $Fixture).Path
$base=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../target/Hosted fixtures')).Path
if(!$dir.StartsWith($base+'\Test-') -or (Split-Path -Leaf $dir) -ne 'Hosted'){throw 'Fixture directory only'}
$rsa=[System.Security.Cryptography.RSACng]::new(2048)
try {
 $req=[System.Security.Cryptography.X509Certificates.CertificateRequest]::new('CN=localhost',$rsa,[System.Security.Cryptography.HashAlgorithmName]::SHA256,[System.Security.Cryptography.RSASignaturePadding]::Pkcs1)
 $san=[System.Security.Cryptography.X509Certificates.SubjectAlternativeNameBuilder]::new()
 $san.AddDnsName('localhost')
 $req.CertificateExtensions.Add($san.Build())
 $cert=$req.CreateSelfSigned([DateTimeOffset]::Now.AddMinutes(-1),[DateTimeOffset]::Now.AddHours(1))
 $pk=$rsa.Key.Export([System.Security.Cryptography.CngKeyBlobFormat]::Pkcs8PrivateBlob)
 foreach($item in @(@('key.pem','PRIVATE KEY',$pk),@('certificate.pem','CERTIFICATE',$cert.RawData))){
  $pem=[Convert]::ToBase64String($item[2],[Base64FormattingOptions]::InsertLineBreaks)
  [IO.File]::WriteAllText((Join-Path $dir $item[0]),"-----BEGIN $($item[1])-----`n$pem`n-----END $($item[1])-----`n")
 }
 $cert.Dispose()
}finally{$rsa.Dispose()}
