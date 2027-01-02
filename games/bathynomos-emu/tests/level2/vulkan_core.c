/*
 * A libretro core for the level 2 scenarios that draws with Vulkan, on a device that it
 * creates itself. It has no sound, and no save.
 *
 * Its picture, 240x160, is that of test_core.c without the markers: four quadrants (red
 * top-left, green top-right, blue bottom-left, white bottom-right), and along the bottom,
 * 24 cells of 10x8 pixels giving the frame count in binary, least significant bit first,
 * white for 1.
 *
 * It submits the commands of its even frames and has the frontend wait for a semaphore, and
 * leaves those of its odd frames to the frontend. One frame in REPEATED repeats the picture
 * before it, and the commands of the next wait for the semaphore that the frontend signals.
 *
 * When the game's content ends with LARGE_SUFFIX, frame LARGE_FRAME is larger than the core
 * said it can be.
 */

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define VK_NO_PROTOTYPES
#include <vulkan/vulkan_core.h>

#define RETRO_API_VERSION 1
#define RETRO_ENVIRONMENT_SET_HW_RENDER 14
#define RETRO_ENVIRONMENT_GET_HW_RENDER_INTERFACE (41 | 0x10000)
#define RETRO_ENVIRONMENT_SET_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE (43 | 0x10000)
#define RETRO_HW_CONTEXT_VULKAN 6
#define RETRO_HW_FRAME_BUFFER_VALID ((const void *)-1)
#define RETRO_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_VULKAN 0

#define WIDTH 240
#define HEIGHT 160
#define LARGE_SUFFIX "LARGE"
#define LARGE_FRAME 30
#define REPEATED 16
#define COUNTER_BITS 24
#define CELL_WIDTH 10
#define CELL_HEIGHT 8
#define MOST_FRAMES_IN_FLIGHT 8

#define RED 0xFF0000FF
#define GREEN 0xFF00FF00
#define BLUE 0xFFFF0000
#define WHITE 0xFFFFFFFF
#define BLACK 0xFF000000

struct retro_system_info {
    const char *library_name;
    const char *library_version;
    const char *valid_extensions;
    bool need_fullpath;
    bool block_extract;
};

struct retro_system_av_info {
    struct {
        unsigned base_width, base_height, max_width, max_height;
        float aspect_ratio;
    } geometry;
    struct {
        double fps, sample_rate;
    } timing;
};

struct retro_game_info {
    const char *path;
    const void *data;
    size_t size;
    const char *meta;
};

struct retro_hw_render_callback {
    unsigned context_type;
    void (*context_reset)(void);
    uintptr_t (*get_current_framebuffer)(void);
    void (*(*get_proc_address)(const char *name))(void);
    bool depth, stencil, bottom_left_origin;
    unsigned version_major, version_minor;
    bool cache_context;
    void (*context_destroy)(void);
    bool debug_context;
};

struct retro_vulkan_image {
    VkImageView image_view;
    VkImageLayout image_layout;
    VkImageViewCreateInfo create_info;
};

struct retro_vulkan_context {
    VkPhysicalDevice gpu;
    VkDevice device;
    VkQueue queue;
    uint32_t queue_family_index;
    VkQueue presentation_queue;
    uint32_t presentation_queue_family_index;
};

struct retro_hw_render_context_negotiation_interface_vulkan {
    unsigned interface_type;
    unsigned interface_version;
    const VkApplicationInfo *(*get_application_info)(void);
    bool (*create_device)(struct retro_vulkan_context *context, VkInstance instance,
                          VkPhysicalDevice gpu, VkSurfaceKHR surface,
                          PFN_vkGetInstanceProcAddr get_instance_proc_addr,
                          const char **required_device_extensions,
                          unsigned num_required_device_extensions,
                          const char **required_device_layers,
                          unsigned num_required_device_layers,
                          const VkPhysicalDeviceFeatures *required_features);
    void (*destroy_device)(void);
};

struct retro_hw_render_interface_vulkan {
    unsigned interface_type;
    unsigned interface_version;
    void *handle;
    VkInstance instance;
    VkPhysicalDevice gpu;
    VkDevice device;
    PFN_vkGetDeviceProcAddr get_device_proc_addr;
    PFN_vkGetInstanceProcAddr get_instance_proc_addr;
    VkQueue queue;
    unsigned queue_index;
    void (*set_image)(void *handle, const struct retro_vulkan_image *image,
                      uint32_t num_semaphores, const VkSemaphore *semaphores,
                      uint32_t src_queue_family);
    uint32_t (*get_sync_index)(void *handle);
    uint32_t (*get_sync_index_mask)(void *handle);
    void (*set_command_buffers)(void *handle, uint32_t num_cmd, const VkCommandBuffer *cmd);
    void (*wait_sync_index)(void *handle);
    void (*lock_queue)(void *handle);
    void (*unlock_queue)(void *handle);
    void (*set_signal_semaphore)(void *handle, VkSemaphore semaphore);
};

typedef bool (*retro_environment_t)(unsigned cmd, void *data);
typedef void (*retro_video_refresh_t)(const void *data, unsigned width, unsigned height,
                                      size_t pitch);
typedef void (*retro_input_poll_t)(void);

/* What one of the frames in flight is drawn with. */
struct frame {
    VkBuffer pixels;
    VkDeviceMemory pixels_memory;
    uint32_t *mapped;
    VkImage image;
    VkDeviceMemory image_memory;
    VkImageView view;
    VkCommandBuffer commands;
    VkSemaphore drawn;
};

static retro_environment_t environment;
static retro_video_refresh_t video_refresh;
static retro_input_poll_t input_poll;

static bool draws_too_large;
static uint32_t frames_run;
static const struct retro_hw_render_interface_vulkan *vulkan;
static VkCommandPool pool;
static struct frame frames[MOST_FRAMES_IN_FLIGHT];
static VkSemaphore repeated;
static bool awaits_repeated;

#define DEVICE_FUNCTIONS(f)                                                                     \
    f(AllocateCommandBuffers) f(AllocateMemory) f(BeginCommandBuffer) f(BindBufferMemory)       \
    f(BindImageMemory) f(CmdCopyBufferToImage) f(CmdPipelineBarrier) f(CreateBuffer)            \
    f(CreateCommandPool) f(CreateImage) f(CreateImageView) f(CreateSemaphore) f(DestroyBuffer)  \
    f(DestroyCommandPool) f(DestroyImage) f(DestroyImageView) f(DestroySemaphore)               \
    f(DeviceWaitIdle) f(EndCommandBuffer) f(FreeMemory) f(GetBufferMemoryRequirements)          \
    f(GetImageMemoryRequirements) f(MapMemory) f(QueueSubmit)

#define DECLARE(name) static PFN_vk##name vk##name;
DEVICE_FUNCTIONS(DECLARE)

static void check(VkResult result, const char *what)
{
    if (result == VK_SUCCESS)
        return;
    fprintf(stderr, "%s failed: %d\n", what, result);
    abort();
}

#define CHECK(call) check(call, #call)

static const VkApplicationInfo *get_application_info(void)
{
    static const VkApplicationInfo application = {
        .sType = VK_STRUCTURE_TYPE_APPLICATION_INFO,
        .apiVersion = VK_API_VERSION_1_1,
    };
    return &application;
}

static bool create_device(struct retro_vulkan_context *context, VkInstance instance,
                          VkPhysicalDevice gpu, VkSurfaceKHR surface,
                          PFN_vkGetInstanceProcAddr get_instance_proc_addr,
                          const char **extensions, unsigned num_extensions, const char **layers,
                          unsigned num_layers, const VkPhysicalDeviceFeatures *features)
{
    (void)surface;
    PFN_vkCreateDevice create =
        (PFN_vkCreateDevice)get_instance_proc_addr(instance, "vkCreateDevice");
    PFN_vkGetDeviceProcAddr get_device_proc_addr =
        (PFN_vkGetDeviceProcAddr)get_instance_proc_addr(instance, "vkGetDeviceProcAddr");
    VkDeviceQueueCreateInfo queue = {
        .sType = VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO,
        .queueCount = 1,
        .pQueuePriorities = (const float[]){1.0f},
    };
    VkDeviceCreateInfo info = {
        .sType = VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO,
        .queueCreateInfoCount = 1,
        .pQueueCreateInfos = &queue,
        .enabledLayerCount = num_layers,
        .ppEnabledLayerNames = layers,
        .enabledExtensionCount = num_extensions,
        .ppEnabledExtensionNames = extensions,
        .pEnabledFeatures = features,
    };
    VkDevice device;
    if (create(gpu, &info, NULL, &device) != VK_SUCCESS)
        return false;
    *context = (struct retro_vulkan_context){.gpu = gpu, .device = device};
    PFN_vkGetDeviceQueue get_queue =
        (PFN_vkGetDeviceQueue)get_device_proc_addr(device, "vkGetDeviceQueue");
    get_queue(device, 0, 0, &context->queue);
    context->presentation_queue = context->queue;
    fprintf(stderr, "device created by the core\n");
    return true;
}

static void destroy_device(void) { fprintf(stderr, "device released by the core\n"); }

/* The software drivers that the scenarios run on have all their memory in the first type. */
static VkDeviceMemory allocate(VkDeviceSize size)
{
    VkMemoryAllocateInfo info = {
        .sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO,
        .allocationSize = size,
    };
    VkDeviceMemory memory;
    CHECK(vkAllocateMemory(vulkan->device, &info, NULL, &memory));
    return memory;
}

static VkImageViewCreateInfo view_of(const struct frame *frame)
{
    return (VkImageViewCreateInfo){
        .sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO,
        .image = frame->image,
        .viewType = VK_IMAGE_VIEW_TYPE_2D,
        .format = VK_FORMAT_R8G8B8A8_UNORM,
        .subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1},
    };
}

static void create_frame(struct frame *frame)
{
    VkDevice device = vulkan->device;
    VkMemoryRequirements needs;

    VkBufferCreateInfo buffer = {
        .sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO,
        .size = WIDTH * HEIGHT * sizeof(uint32_t),
        .usage = VK_BUFFER_USAGE_TRANSFER_SRC_BIT,
    };
    CHECK(vkCreateBuffer(device, &buffer, NULL, &frame->pixels));
    vkGetBufferMemoryRequirements(device, frame->pixels, &needs);
    frame->pixels_memory = allocate(needs.size);
    CHECK(vkBindBufferMemory(device, frame->pixels, frame->pixels_memory, 0));
    CHECK(vkMapMemory(device, frame->pixels_memory, 0, VK_WHOLE_SIZE, 0,
                      (void **)&frame->mapped));

    VkImageCreateInfo image = {
        .sType = VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO,
        .imageType = VK_IMAGE_TYPE_2D,
        .format = VK_FORMAT_R8G8B8A8_UNORM,
        .extent = {WIDTH, HEIGHT, 1},
        .mipLevels = 1,
        .arrayLayers = 1,
        .samples = VK_SAMPLE_COUNT_1_BIT,
        .usage = VK_IMAGE_USAGE_TRANSFER_SRC_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT |
                 VK_IMAGE_USAGE_SAMPLED_BIT,
    };
    CHECK(vkCreateImage(device, &image, NULL, &frame->image));
    vkGetImageMemoryRequirements(device, frame->image, &needs);
    frame->image_memory = allocate(needs.size);
    CHECK(vkBindImageMemory(device, frame->image, frame->image_memory, 0));
    VkImageViewCreateInfo view = view_of(frame);
    CHECK(vkCreateImageView(device, &view, NULL, &frame->view));

    VkCommandBufferAllocateInfo commands = {
        .sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO,
        .commandPool = pool,
        .commandBufferCount = 1,
    };
    CHECK(vkAllocateCommandBuffers(device, &commands, &frame->commands));
    VkSemaphoreCreateInfo semaphore = {.sType = VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO};
    CHECK(vkCreateSemaphore(device, &semaphore, NULL, &frame->drawn));
}

static void destroy_frame(struct frame *frame)
{
    VkDevice device = vulkan->device;
    vkDestroySemaphore(device, frame->drawn, NULL);
    vkDestroyImageView(device, frame->view, NULL);
    vkDestroyImage(device, frame->image, NULL);
    vkFreeMemory(device, frame->image_memory, NULL);
    vkDestroyBuffer(device, frame->pixels, NULL);
    vkFreeMemory(device, frame->pixels_memory, NULL);
    *frame = (struct frame){0};
}

static void context_reset(void)
{
    if (!environment(RETRO_ENVIRONMENT_GET_HW_RENDER_INTERFACE, &vulkan))
        abort();
#define LOAD(name) \
    vk##name = (PFN_vk##name)vulkan->get_device_proc_addr(vulkan->device, "vk" #name);
    DEVICE_FUNCTIONS(LOAD)
    VkCommandPoolCreateInfo info = {
        .sType = VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO,
        .flags = VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT,
        .queueFamilyIndex = vulkan->queue_index,
    };
    CHECK(vkCreateCommandPool(vulkan->device, &info, NULL, &pool));
    VkSemaphoreCreateInfo semaphore = {.sType = VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO};
    CHECK(vkCreateSemaphore(vulkan->device, &semaphore, NULL, &repeated));
    uint32_t mask = vulkan->get_sync_index_mask(vulkan->handle);
    for (unsigned i = 0; i < MOST_FRAMES_IN_FLIGHT; i++)
        if (mask >> i & 1)
            create_frame(&frames[i]);
    fprintf(stderr, "context given: Vulkan\n");
}

static void context_destroy(void)
{
    CHECK(vkDeviceWaitIdle(vulkan->device));
    for (unsigned i = 0; i < MOST_FRAMES_IN_FLIGHT; i++)
        destroy_frame(&frames[i]);
    vkDestroySemaphore(vulkan->device, repeated, NULL);
    vkDestroyCommandPool(vulkan->device, pool, NULL);
    fprintf(stderr, "context lost: Vulkan\n");
}

static uint32_t pixel(unsigned x, unsigned y)
{
    if (y >= HEIGHT - CELL_HEIGHT && x < COUNTER_BITS * CELL_WIDTH)
        return frames_run >> (x / CELL_WIDTH) & 1 ? WHITE : BLACK;
    if (y < HEIGHT / 2)
        return x < WIDTH / 2 ? RED : GREEN;
    return x < WIDTH / 2 ? BLUE : WHITE;
}

static void record(const struct frame *frame)
{
    VkCommandBufferBeginInfo begin = {
        .sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO,
        .flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT,
    };
    VkImageMemoryBarrier barrier = {
        .sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,
        .dstAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT,
        .oldLayout = VK_IMAGE_LAYOUT_UNDEFINED,
        .newLayout = VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
        .srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED,
        .dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED,
        .image = frame->image,
        .subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1},
    };
    VkBufferImageCopy copy = {
        .imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1},
        .imageExtent = {WIDTH, HEIGHT, 1},
    };
    CHECK(vkBeginCommandBuffer(frame->commands, &begin));
    vkCmdPipelineBarrier(frame->commands, VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT,
                         VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 0, NULL, 0, NULL, 1, &barrier);
    vkCmdCopyBufferToImage(frame->commands, frame->pixels, frame->image,
                           VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &copy);
    barrier.srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
    barrier.dstAccessMask = VK_ACCESS_SHADER_READ_BIT;
    barrier.oldLayout = VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL;
    barrier.newLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
    vkCmdPipelineBarrier(frame->commands, VK_PIPELINE_STAGE_TRANSFER_BIT,
                         VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, 0, 0, NULL, 0, NULL, 1, &barrier);
    CHECK(vkEndCommandBuffer(frame->commands));
}

static void submit(const struct frame *frame)
{
    VkSubmitInfo work = {
        .sType = VK_STRUCTURE_TYPE_SUBMIT_INFO,
        .waitSemaphoreCount = awaits_repeated,
        .pWaitSemaphores = &repeated,
        .pWaitDstStageMask = (const VkPipelineStageFlags[]){VK_PIPELINE_STAGE_ALL_COMMANDS_BIT},
        .commandBufferCount = 1,
        .pCommandBuffers = &frame->commands,
        .signalSemaphoreCount = 1,
        .pSignalSemaphores = &frame->drawn,
    };
    vulkan->lock_queue(vulkan->handle);
    CHECK(vkQueueSubmit(vulkan->queue, 1, &work, VK_NULL_HANDLE));
    vulkan->unlock_queue(vulkan->handle);
    awaits_repeated = false;
}

void retro_run(void)
{
    input_poll();
    vulkan->wait_sync_index(vulkan->handle);
    if (frames_run % REPEATED == REPEATED - 1) {
        vulkan->set_signal_semaphore(vulkan->handle, repeated);
        awaits_repeated = true;
        video_refresh(NULL, WIDTH, HEIGHT, 0);
        frames_run++;
        return;
    }
    struct frame *frame = &frames[vulkan->get_sync_index(vulkan->handle)];
    for (unsigned y = 0; y < HEIGHT; y++)
        for (unsigned x = 0; x < WIDTH; x++)
            frame->mapped[y * WIDTH + x] = pixel(x, y);
    record(frame);

    struct retro_vulkan_image image = {
        .image_view = frame->view,
        .image_layout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
        .create_info = view_of(frame),
    };
    bool submits = frames_run % 2 == 0;
    if (submits)
        submit(frame);
    else
        vulkan->set_command_buffers(vulkan->handle, 1, &frame->commands);
    vulkan->set_image(vulkan->handle, &image, submits, &frame->drawn, VK_QUEUE_FAMILY_IGNORED);
    unsigned scale = draws_too_large && frames_run == LARGE_FRAME ? 2 : 1;
    video_refresh(RETRO_HW_FRAME_BUFFER_VALID, scale * WIDTH, scale * HEIGHT, 0);
    frames_run++;
}

bool retro_load_game(const struct retro_game_info *game)
{
    static struct retro_hw_render_callback hardware = {
        .context_type = RETRO_HW_CONTEXT_VULKAN,
        .context_reset = context_reset,
        .version_major = VK_API_VERSION_1_1,
        .context_destroy = context_destroy,
    };
    static const struct retro_hw_render_context_negotiation_interface_vulkan negotiation = {
        .interface_type = RETRO_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_VULKAN,
        .interface_version = 1,
        .get_application_info = get_application_info,
        .create_device = create_device,
        .destroy_device = destroy_device,
    };
    size_t length = strlen(LARGE_SUFFIX);
    draws_too_large = game->size >= length &&
                      memcmp((const char *)game->data + game->size - length, LARGE_SUFFIX,
                             length) == 0;
    return environment(RETRO_ENVIRONMENT_SET_HW_RENDER, &hardware) &&
           environment(RETRO_ENVIRONMENT_SET_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE,
                       (void *)&negotiation);
}

void retro_unload_game(void) { fprintf(stderr, "game unloaded\n"); }

void retro_get_system_info(struct retro_system_info *info)
{
    *info = (struct retro_system_info){
        .library_name = "BathynomOS Vulkan test core",
        .library_version = "1",
        .valid_extensions = "test",
    };
}

void retro_get_system_av_info(struct retro_system_av_info *info)
{
    *info = (struct retro_system_av_info){
        .geometry = {WIDTH, HEIGHT, WIDTH, HEIGHT, 1.5f},
        .timing = {60.0, 32768.0},
    };
}

void retro_set_environment(retro_environment_t cb) { environment = cb; }
void retro_set_video_refresh(retro_video_refresh_t cb) { video_refresh = cb; }
void retro_set_audio_sample(void (*cb)(int16_t left, int16_t right)) { (void)cb; }
void retro_set_audio_sample_batch(size_t (*cb)(const int16_t *data, size_t frames)) { (void)cb; }
void retro_set_input_poll(retro_input_poll_t cb) { input_poll = cb; }
void retro_set_input_state(int16_t (*cb)(unsigned, unsigned, unsigned, unsigned)) { (void)cb; }
void retro_set_controller_port_device(unsigned port, unsigned device)
{
    (void)port; (void)device;
}
unsigned retro_api_version(void) { return RETRO_API_VERSION; }
void retro_init(void) {}
void retro_deinit(void) {}
void retro_reset(void) { frames_run = 0; }
void *retro_get_memory_data(unsigned id) { (void)id; return NULL; }
size_t retro_get_memory_size(unsigned id) { (void)id; return 0; }
size_t retro_serialize_size(void) { return 0; }
bool retro_serialize(void *data, size_t size) { (void)data; (void)size; return false; }
bool retro_unserialize(const void *data, size_t size) { (void)data; (void)size; return false; }
void retro_cheat_reset(void) {}
void retro_cheat_set(unsigned index, bool enabled, const char *code)
{
    (void)index; (void)enabled; (void)code;
}
bool retro_load_game_special(unsigned type, const struct retro_game_info *info, size_t num)
{
    (void)type; (void)info; (void)num;
    return false;
}
unsigned retro_get_region(void) { return 0; }
