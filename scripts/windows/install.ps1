# Sail per Windows: installa o aggiorna all'ultima versione, e la avvia.
#
#   irm <indirizzo di questo script> | iex
#
# - Scarica Sail-windows-x64.zip (l'indirizzo è in $release qui sotto; con
#   la variabile SAIL_ZIP usa invece uno zip già sul disco, per le prove).
# - Chiude la Sail installata se è aperta, solo quella: prima le chiede di
#   chiudersi, così salva le sue schede.
# - La mette in %LOCALAPPDATA%\Programs\Sail. I dati restano dove sono, in
#   %APPDATA%\Sail e %LOCALAPPDATA%\Sail.
# - Crea il collegamento «Sail» nel menu Start.
# - La registra fra i browser di Windows (per sceglierla in App
#   predefinite) e per i link sail://, solo per questo utente: niente
#   amministratore.
# - La avvia.
#
# Rilanciare lo stesso comando aggiorna all'ultima versione.

& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'

    $release = 'https://github.com/Manuel-Mezzanotte/Sail/releases/latest/download/Sail-windows-x64.zip'
    $dir = Join-Path $env:LOCALAPPDATA 'Programs\Sail'
    $exe = Join-Path $dir 'sail.exe'

    # 1. Il pacchetto: scaricato, o quello indicato per le prove.
    $zip = $env:SAIL_ZIP
    $downloaded = $false
    if (-not $zip) {
        $zip = Join-Path $env:TEMP 'Sail-windows-x64.zip'
        Write-Host 'Scarico Sail...'
        Invoke-WebRequest -Uri $release -OutFile $zip -UseBasicParsing
        $downloaded = $true
    }

    # 2. La Sail installata, se è aperta: le si chiede di chiudersi, poi la
    #    si ferma. Le altre Sail (le prove, un'altra cartella) non si toccano.
    $running = Get-Process sail -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }
    if ($running) {
        Write-Host 'Chiudo Sail...'
        $running | ForEach-Object { [void]$_.CloseMainWindow() }
        $running | ForEach-Object { if (-not $_.WaitForExit(8000)) { Stop-Process -Id $_.Id -Force } }
    }

    # 3. Il programma, al suo posto.
    New-Item -ItemType Directory -Force $dir | Out-Null
    Expand-Archive -Path $zip -DestinationPath $dir -Force
    Unblock-File -Path $exe
    if ($downloaded) { Remove-Item $zip -ErrorAction SilentlyContinue }

    # 4. Il collegamento nel menu Start.
    $programs = [Environment]::GetFolderPath('Programs')
    $shell = New-Object -ComObject WScript.Shell
    $link = $shell.CreateShortcut((Join-Path $programs 'Sail.lnk'))
    $link.TargetPath = $exe
    $link.WorkingDirectory = $dir
    $link.Description = 'Sail, un browser personale e leggero'
    $link.Save()

    # 5. Sail fra i browser di Windows e per i link sail://, per questo
    #    utente. «SailHTML» è il nome che Sail cerca per sapere se è il
    #    browser predefinito (crates\windows\src\system.rs, PROG_ID).
    $open = "`"$exe`" `"%1`""
    function Set-Key([string]$path, [hashtable]$values) {
        $key = "Registry::HKEY_CURRENT_USER\$path"
        if (-not (Test-Path -LiteralPath $key)) { New-Item -Path $key -Force | Out-Null }
        foreach ($name in $values.Keys) {
            $value = $values[$name]
            if ($name -eq '') { Set-Item -LiteralPath $key -Value $value }
            else { New-ItemProperty -LiteralPath $key -Name $name -Value $value -PropertyType String -Force | Out-Null }
        }
    }
    Set-Key 'Software\Classes\SailHTML' @{ '' = 'Pagina web di Sail' }
    Set-Key 'Software\Classes\SailHTML\DefaultIcon' @{ '' = "$exe,0" }
    Set-Key 'Software\Classes\SailHTML\shell\open\command' @{ '' = $open }
    Set-Key 'Software\Classes\sail' @{ '' = 'URL:Sail'; 'URL Protocol' = '' }
    Set-Key 'Software\Classes\sail\DefaultIcon' @{ '' = "$exe,0" }
    Set-Key 'Software\Classes\sail\shell\open\command' @{ '' = $open }
    $client = 'Software\Clients\StartMenuInternet\Sail'
    Set-Key $client @{ '' = 'Sail' }
    Set-Key "$client\DefaultIcon" @{ '' = "$exe,0" }
    Set-Key "$client\shell\open\command" @{ '' = "`"$exe`"" }
    Set-Key "$client\Capabilities" @{
        'ApplicationName' = 'Sail'
        'ApplicationDescription' = 'Un browser personale e leggero'
        'ApplicationIcon' = "$exe,0"
    }
    Set-Key "$client\Capabilities\StartMenu" @{ 'StartMenuInternet' = 'Sail' }
    Set-Key "$client\Capabilities\URLAssociations" @{ 'http' = 'SailHTML'; 'https' = 'SailHTML' }
    Set-Key "$client\Capabilities\FileAssociations" @{ '.htm' = 'SailHTML'; '.html' = 'SailHTML'; '.xhtml' = 'SailHTML'; '.svg' = 'SailHTML' }
    Set-Key 'Software\RegisteredApplications' @{ 'Sail' = "$client\Capabilities" }

    # 6. Sail, avviata.
    $version = (Get-Item $exe).VersionInfo.ProductVersion
    Write-Host "Sail $version installata in $dir."
    Write-Host 'Per farne il browser predefinito: Impostazioni > App > App predefinite > Sail.'
    Start-Process -FilePath $exe
}
