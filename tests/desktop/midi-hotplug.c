// Interactive CoreMIDI fixture. Only MIDIReceived on the virtual source this process owns.
#include <CoreMIDI/CoreMIDI.h>
#include <CoreFoundation/CoreFoundation.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static MIDIClientRef client;
static MIDIEndpointRef source;
static CFStringRef name;
static void check(OSStatus s, const char *action) {
    if (s) { fprintf(stderr,"%s: %d\n",action,(int)s); exit(1); }
}
static void drop(void) {
    if (source) check(MIDIEndpointDispose(source),"dispose");
    source = 0;
}
static void create(SInt32 uid) {
    if (!uid || source) exit(2);
    check(MIDISourceCreate(client,name,&source),"create");
    check(MIDIObjectSetIntegerProperty(source,kMIDIPropertyUniqueID,uid),"assign private UID");
    SInt32 got=0;
    check(MIDIObjectGetIntegerProperty(source,kMIDIPropertyUniqueID,&got),"check private UID");
    if (got!=uid) exit(3);
    CFStringRef title = NULL;
    check(MIDIObjectGetStringProperty(source,kMIDIPropertyDisplayName,&title),"get title");
    if (!CFEqual(title,name)) { CFShow(title); exit(4); }
    CFRelease(title);
    printf("up uid=%d ref=%u\n",got,source);
}
static void sendMessage(UInt8 status, UInt8 a, UInt8 b) {
    if (!source) exit(5);
    const Byte bytes[]={status,a,b};
    MIDIPacketList list;
    if (!MIDIPacketListAdd(&list,sizeof(list),MIDIPacketListInit(&list),0,sizeof(bytes),bytes)) exit(6);
    check(MIDIReceived(source,&list),"virtual key");
}
int main(int argc, char **argv) {
    if (argc!=2 || strncmp(argv[1],"NOTE Hotplug QA ",16)) return 2;
    setvbuf(stdout,NULL,_IONBF,0);
    name=CFStringCreateWithCString(NULL,argv[1],kCFStringEncodingUTF8);
    check(MIDIClientCreate(name,NULL,NULL,&client),"client");
    printf("ready\n");
    char line[128],cmd[40];
    int arg;
    while (fgets(line,sizeof(line),stdin)) {
        if (sscanf(line,"%39s %d",cmd,&arg)!=2) return 3;
        if (!strcmp(cmd,"up")) create(arg);
        else if (!strcmp(cmd,"down")) {drop();puts("down");}
        else if (!strcmp(cmd,"replace")) {drop();usleep(18000);create(arg);}
        else if (!strcmp(cmd,"press") && arg>0 && arg<128) { sendMessage(0x90,arg,94);puts("pressed"); }
        else if (!strcmp(cmd,"release") && arg>0 && arg<128) { sendMessage(0x80,arg,0);puts("released"); }
        else if (!strcmp(cmd,"pedal")) {sendMessage(0xB0,64,arg?127:0);puts("pedal");}
        else if (!strcmp(cmd,"offline")) {
            if (!source) return 4;
            check(MIDIObjectSetIntegerProperty(source,kMIDIPropertyOffline,arg),"offline");
            puts("offline flag set");
        } else return 7;
    }
    drop();MIDIClientDispose(client);CFRelease(name);return 0;
}
