pub trait DeviceDestructible {
    unsafe fn destroy(self, device: &ash::Device);
}
