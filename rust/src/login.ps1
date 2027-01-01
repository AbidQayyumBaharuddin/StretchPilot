# The sign-in task of the installed copy. startup.rs runs this with the program folder as
# the current one and the operation in STRETCHPILOT_OPERATION: read, add or remove.
# Exit 10: the task is there and enabled. Exit 11: it is not. Anything else: not verified.
# Name, description and action are those of 1.3.0, and Setup.iss removes exactly these.
$ErrorActionPreference='Stop'
try{
    $sid=[Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    $name='StretchPilot-Login-'+$sid
    $mark='StretchPilot interactive sign-in v1'
    $folder=[Environment]::CurrentDirectory.TrimEnd('\')
    $exe=$folder+'\StretchPilot.exe'
    $service=[Activator]::CreateInstance([Type]::GetTypeFromProgID('Schedule.Service'))
    $service.Connect()
    $root=$service.GetFolder('\')
    # A task of the same name that somebody else made is never used, changed or removed.
    function Find{
        foreach($task in $root.GetTasks(1)){
            if($task.Name -ine $name){continue}
            $set=$task.Definition
            if($set.RegistrationInfo.Description -cne $mark -or $set.Actions.Count -ne 1){throw 'Another task has this name'}
            $action=$set.Actions.Item(1)
            if($action.Type -ne 0 -or $action.Path -ine $exe -or $action.Arguments -cne '--login'){throw 'Another task has this name'}
            return $task
        }
    }
    $found=Find
    switch -CaseSensitive ($env:STRETCHPILOT_OPERATION){
        'read'{}
        'add'{
            if($found){$found.Enabled=$true}
            else{
                $new=$service.NewTask(0)
                $new.RegistrationInfo.Description=$mark
                $new.Principal.UserId=$sid
                $new.Principal.LogonType=3 # only while this user is signed in
                $new.Principal.RunLevel=1 # with administrator rights, so Windows does not ask
                $new.Settings.DisallowStartIfOnBatteries=$false
                $new.Settings.StopIfGoingOnBatteries=$false
                $new.Settings.ExecutionTimeLimit='PT0S' # no limit
                $new.Settings.MultipleInstances=2 # never a second one
                $new.Settings.Priority=5 # like a program opened by hand. The default is lower
                $start=$new.Triggers.Create(9) # at sign-in
                $start.UserId=$sid
                $start.Delay='PT12S'
                $action=$new.Actions.Create(0)
                $action.Path=$exe
                $action.Arguments='--login'
                $action.WorkingDirectory=$folder
                [void]$root.RegisterTaskDefinition($name,$new,2,$null,$null,3) # never replaces one
            }
        }
        'remove'{if($found){$root.DeleteTask($name,0)}}
        default{throw 'Unknown operation'}
    }
    $found=Find
    if($found -and $found.Enabled){exit 10}
    exit 11
}catch{exit 1}
