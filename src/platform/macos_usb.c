// Minimal IOKit shim: HID class SET_REPORT / GET_REPORT (feature) sent as USB control
// transfers on endpoint 0.
//
// Going through IOUSBDeviceInterface instead of IOHIDDevice means macOS does not ask for
// "Input Monitoring" permission: we never open the HID mouse interface, we only send the
// same control requests the HID driver would send.
#include <CoreFoundation/CoreFoundation.h>
#include <IOKit/IOCFPlugIn.h>
#include <IOKit/IOKitLib.h>
#include <IOKit/usb/IOUSBLib.h>
#include <stdint.h>

typedef IOUSBDeviceInterface **DevRef;

static void set_int(CFMutableDictionaryRef dict, CFStringRef key, int value) {
    CFNumberRef num = CFNumberCreate(kCFAllocatorDefault, kCFNumberIntType, &value);
    CFDictionarySetValue(dict, key, num);
    CFRelease(num);
}

// Returns an opaque device handle, or NULL when no matching device is attached.
void *halodock_usb_open(uint16_t vid, uint16_t pid) {
    CFMutableDictionaryRef match = IOServiceMatching(kIOUSBDeviceClassName);
    if (!match) return NULL;
    set_int(match, CFSTR(kUSBVendorID), vid);
    set_int(match, CFSTR(kUSBProductID), pid);

    // IOServiceGetMatchingService consumes the dictionary reference.
    io_service_t service = IOServiceGetMatchingService(kIOMainPortDefault, match);
    if (!service) return NULL;

    IOCFPlugInInterface **plugin = NULL;
    SInt32 score = 0;
    kern_return_t kr = IOCreatePlugInInterfaceForService(
        service, kIOUSBDeviceUserClientTypeID, kIOCFPlugInInterfaceID, &plugin, &score);
    IOObjectRelease(service);
    if (kr != KERN_SUCCESS || !plugin) return NULL;

    DevRef dev = NULL;
    HRESULT hr = (*plugin)->QueryInterface(
        plugin, CFUUIDGetUUIDBytes(kIOUSBDeviceInterfaceID), (LPVOID *)&dev);
    IODestroyPlugInInterface(plugin);
    if (hr != S_OK || !dev) return NULL;
    return dev;
}

static int32_t control(void *handle, uint8_t type, uint8_t request, void *buf, uint16_t len) {
    DevRef dev = (DevRef)handle;
    IOUSBDevRequest req = {
        .bmRequestType = type,
        .bRequest = request,
        .wValue = 0x0300, // report type 3 = feature, report id 0
        .wIndex = 0,      // interface 0
        .wLength = len,
        .pData = buf,
    };
    return (int32_t)(*dev)->DeviceRequest(dev, &req);
}

// Host-to-device, class, interface; HID SET_REPORT.
int32_t halodock_usb_set_feature(void *handle, const uint8_t *buf, uint16_t len) {
    return control(handle, 0x21, 0x09, (void *)buf, len);
}

// Device-to-host, class, interface; HID GET_REPORT.
int32_t halodock_usb_get_feature(void *handle, uint8_t *buf, uint16_t len) {
    return control(handle, 0xA1, 0x01, buf, len);
}

void halodock_usb_close(void *handle) {
    if (handle) {
        DevRef dev = (DevRef)handle;
        (*dev)->Release(dev);
    }
}
