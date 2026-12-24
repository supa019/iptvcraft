param([string]$Folder)
$ErrorActionPreference='Stop'
$shell=New-Object -ComObject Shell.Application
for($i=0;$i -lt 50;$i++){
    foreach($view in $shell.Windows()){
        if($view.Document.Folder.Self.Path -eq $Folder){
            $selected=$view.Document.SelectedItems()
            if($selected.Count -eq 1 -and $selected.Item(0).Name -match '^craft-[a-f0-9]{32}'){
                $view.Quit()
                Write-Output 'Fixture file selected in Explorer'
                return
            }
        }
    }
    Start-Sleep -Milliseconds 100
}
throw 'No fixture selection'
